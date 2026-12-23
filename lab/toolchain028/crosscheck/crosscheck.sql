-- The board has no operation ID. Join by task ID and exact title after validating reference on both API reads.
WITH cases(scenario) AS (VALUES
 ('observed'), ('swapped_operation'), ('wrong_title'), ('wrong_task_id'),
 ('missing_aria'), ('repeated_card'), ('missing_lookup'), ('retry_after_unknown'),
 ('changed_duplicate'), ('repeated_request')
),
raw_events AS (
 SELECT * FROM read_json_auto('../evidence/kb-028.jsonl',format='newline_delimited') WITH ORDINALITY
),
events AS (
 SELECT scenario, * EXCLUDE(scenario) FROM cases CROSS JOIN raw_events
 WHERE NOT (scenario='missing_lookup' AND ordinality=13)
 UNION ALL SELECT 'retry_after_unknown', * REPLACE (14 AS ordinality,'kb-028-req-14' AS requestId)
 FROM raw_events WHERE status='UNKNOWN'
 UNION ALL SELECT 'repeated_request', * FROM raw_events WHERE status='DUPLICATE'
),
history AS (
 SELECT *, countif(status='UNKNOWN') OVER(PARTITION BY scenario, operationId ORDER BY ordinality
                    ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING) AS earlier_unknown
 FROM events
),
audit AS (
 SELECT scenario,count(*) AS requests,count(DISTINCT requestId) AS unique_requests,
 countif(requestId='kb-028-req-' || ordinality AND reply.status=status) AS ordered_receipts,
 countif(status='UNKNOWN' AND tool='task_create' AND reply.operationId=operationId AND reply.retry=false
   AND mode='lab-discard-reply' AND reply.reason='CONTROLLED_REPLY_DISCARD' AND dbRows=1) AS unknown_calls,
 countif(earlier_unknown>0 AND tool='task_lookup' AND status='VERIFIED' AND dbRows=1) AS reads_after_unknown,
 countif(earlier_unknown>0 AND tool!='task_lookup') AS nonreads_after_unknown,
 countif(status='DUPLICATE' AND tool='task_create' AND reply.retry=false AND dbRows=1) AS duplicate_calls,
 countif(status='REJECTED' AND reply.reason='PREVIEW_MISMATCH' AND dbRows=0) AS rejected,
 countif(status='CONFLICT' AND reply.retry=false AND dbRows=1) AS conflicts,
 countif(status='INVALID' AND tool='task_preview' AND dbRows=0) AS invalid_preview,
 countif(status='NOT_FOUND' AND tool='task_lookup' AND dbRows=0) AS empty_before,
 countif(status='OK' AND tool='board_status' AND reply.scope='synthetic' AND reply.projectId=1) AS project_ok
 FROM history GROUP BY scenario
),
reads AS (
 SELECT scenario, operationId AS op, requestId AS receipt, reply.task.id AS task, reply.task.title AS title, ordinality
 FROM events WHERE tool='task_lookup' AND status='VERIFIED' AND mode='mcp'
 AND dbRows=1 AND reply.dbRows=1 AND reply.apiMatch AND operationId=reply.operationId AND operationId=reply.task.reference
),
paired_dupes AS (
 SELECT a.scenario, count(*) AS duplicate_pairs
 FROM events a JOIN events d ON a.scenario=d.scenario AND a.operationId=d.operationId
 JOIN reads r ON a.scenario=r.scenario AND a.operationId=r.op
 WHERE a.status='VERIFIED' AND a.tool='task_create' AND d.status='DUPLICATE' AND d.tool='task_create'
 AND a.ordinality<d.ordinality AND d.ordinality<r.ordinality AND a.dbRows=1 AND d.dbRows=1
 AND a.reply.operationId=r.op AND a.reply.verification=d.reply.verification
 AND d.reply.verification.status='VERIFIED' AND d.reply.verification.apiMatch AND d.reply.verification.dbRows=1
 AND d.reply.verification.operationId=r.op AND d.reply.verification.task.reference=r.op
 AND d.reply.verification.task.title=r.title AND d.reply.verification.task.id + IF(a.scenario='changed_duplicate',1,0)=r.task
 GROUP BY a.scenario
),
board AS (SELECT * FROM read_json_auto('../browser/evidence/board.json')),
cards AS (
 SELECT unnest(bridge.result.tasks) AS card FROM board
 WHERE bridge.connection.authorized AND bridge.result.authorized AND bridge.result.status='OK'
),
visible AS (
 SELECT scenario, card.id AS task, IF(scenario='wrong_title' AND card.id=1, 'Other',card.title) AS title
 FROM cards CROSS JOIN cases
 UNION ALL SELECT 'repeated_card', card.id, card.title FROM cards WHERE card.id=1
),
links AS (
 SELECT unnest(mcp.ariaTaskLinks) AS link FROM board
),
aria AS (
 SELECT scenario,link.id+IF(scenario='wrong_task_id' AND link.id=1,1,0) AS task,link.title AS title
 FROM links CROSS JOIN cases WHERE NOT (scenario='missing_aria' AND link.id=2)
),
inspector AS (
 SELECT unnest([lookup,recovery]) AS item FROM read_json_auto('../browser/evidence/inspector-rust.json')
 WHERE status.value.scope='synthetic' AND status.value.projectId=1 AND status.value.status='OK'
),
lookup AS (
 SELECT scenario, IF(scenario='swapped_operation', IF(item.args.operationId='kb-028-01','kb-028-02','kb-028-01'),item.args.operationId) AS op,
 item.value.task.id AS task,item.value.task.title AS title
 FROM inspector CROSS JOIN cases WHERE item.tool='task_lookup' AND item.value.apiMatch AND item.value.status='VERIFIED'
 AND item.value.dbRows=1 AND item.args.operationId=item.value.operationId AND item.value.task.reference=item.args.operationId
),
matches AS (
 SELECT r.scenario,count(*) AS joined, count(DISTINCT op) AS operations, count(DISTINCT task) AS tasks,
 list(struct_pack(operationId:=op,requestId:=receipt,taskId:=task,title:=title) ORDER BY op) AS detail
 FROM reads r JOIN visible USING(scenario,task,title) JOIN aria USING(scenario,task,title)
 JOIN lookup USING(scenario,op,task,title)
 JOIN events preview ON preview.scenario=r.scenario AND preview.operationId=op AND preview.tool='task_preview'
 AND preview.status='OK' AND preview.reply.plan.operationId=op AND preview.reply.plan.title=title
 AND preview.reply.plan.willWrite=false AND preview.reply.plan.projectId=1 AND preview.dbRows=0 AND preview.ordinality<r.ordinality
 GROUP BY r.scenario
),
stats AS (
 SELECT a.*,coalesce(d.duplicate_pairs,0) AS duplicate_pairs,coalesce(m.joined,0) AS matched_rows,
 coalesce(m.operations,0) AS matched_operations,coalesce(m.tasks,0) AS matched_tasks,
 (SELECT count(*) FROM visible v WHERE v.scenario=a.scenario) AS bridge_cards,
 (SELECT count(*) FROM aria x WHERE x.scenario=a.scenario) AS aria_links,
 IF(a.scenario='observed',m.detail,NULL) AS observed_pairs
 FROM audit a LEFT JOIN paired_dupes d USING(scenario) LEFT JOIN matches m USING(scenario)
)
SELECT *, requests=13 AND unique_requests=requests AND ordered_receipts=requests
 AND unknown_calls=1 AND reads_after_unknown=1 AND nonreads_after_unknown=0
 AND duplicate_calls=1 AND duplicate_pairs=1 AND rejected=1 AND conflicts=1
 AND invalid_preview=1 AND empty_before=1 AND project_ok=1
 AND matched_rows=2 AND matched_operations=2 AND matched_tasks=2 AND bridge_cards=2 AND aria_links=2 AS verified
FROM stats ORDER BY scenario;
