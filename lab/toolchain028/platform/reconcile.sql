WITH recorded AS (
    SELECT unnest(recording.events) AS ev FROM read_json_auto('decisions.json')
), jfr AS (
    SELECT ev."values".operation AS operation_id, ev."values".request AS request_id,
           ev.type AS kind, ev."values".result AS outcome
    FROM recorded
), collected AS (
    SELECT unnest(resourceSpans[1].scopeSpans[1].spans) AS sp
    FROM read_json_auto('spans.jsonl', format='newline_delimited')
), actual AS (
    SELECT sp.traceId AS operation_id, sp.name AS kind,
        list_filter(sp.attributes, lambda x: x.key='lab.request')[1].value.stringValue AS request_id,
        list_filter(sp.attributes, lambda x: x.key='lab.result')[1].value.stringValue AS outcome
    FROM collected
), cases AS (
    SELECT 'observed' AS scenario, * FROM actual
    UNION ALL SELECT 'dropped', * FROM actual WHERE request_id='request-0'
    UNION ALL SELECT 'repeated', * FROM actual
    UNION ALL SELECT 'repeated', * FROM actual WHERE request_id='request-0'
    UNION ALL SELECT 'mismatch', * REPLACE('wrong-operation' AS operation_id) FROM actual
    UNION ALL SELECT 'wrong-result', * REPLACE('accepted' AS outcome) FROM actual
), counts AS (
    SELECT scenario, count(*) AS events, count(DISTINCT operation_id) AS operations,
           count(DISTINCT request_id) AS requests, countif(outcome='duplicate') AS duplicate_decisions,
           count(*) - count(DISTINCT (operation_id,request_id,kind)) AS repeated_records
    FROM cases GROUP BY scenario
), paired AS (
    SELECT scenario, count(DISTINCT (operation_id,request_id,kind)) AS matched
    FROM cases JOIN jfr USING(operation_id,request_id,kind,outcome)
    GROUP BY scenario
)
SELECT counts.*, coalesce(matched,0) AS exact_matches,
       coalesce(matched,0)=(SELECT count(*) FROM jfr) AND events=(SELECT count(*) FROM jfr)
       AND repeated_records=0 AS verified
FROM counts LEFT JOIN paired USING(scenario)
ORDER BY scenario;
