"""Independent oracle for the dedicated local lab. No user, token or password dumps."""
from pathlib import Path
import datetime as dt
import sqlite3
import json
import sys

def check(ok, label):
    if not ok:
        raise ValueError(label)

def run(db, runs):
    conn = sqlite3.connect(Path(db).resolve(strict=True).as_uri()+'?mode=ro', uri=True)
    conn.execute('PRAGMA query_only=ON')
    conn.execute('BEGIN')
    rows = lambda sql: list(conn.execute(sql))
    check(rows('PRAGMA quick_check') == [('ok',)], 'integrity')
    projects = rows('SELECT id,title,owner_id FROM projects ORDER BY id')
    tasks=rows('SELECT id,title,project_id,done,due_date,created_by_id FROM tasks ORDER BY id')
    members=rows('SELECT project_id,username,permission FROM users_projects up JOIN users u ON up.user_id=u.id ORDER BY project_id')
    assigned=rows('SELECT task_id,username FROM task_assignees ta JOIN users u ON ta.user_id=u.id ORDER BY task_id')
    conn.close()
    lost = [p for p in projects if p[1]=='回执缺失核验-046']
    check(len(lost)==1 and lost[0][2]==1, 'lost acknowledgement')
    check(runs in (1,2) and len(projects)==4+runs, 'unexpected project')
    check(len(assigned)==len(members)==runs,'share or assignee count')
    seen=set()
    for number in range(1,runs+1):
        main = [p for p in projects if p[1]==f'深圳项目交付 · flow{number:02}']
        check(len(main)==1 and main[0][2]==1,'duplicate or wrong owner')
        pid=main[0][0]
        seen.add(pid)
        flow=[t for t in tasks if t[2]==pid]
        check(len(flow)==3,'unexpected tasks')
        for i,(t,title) in enumerate(zip(flow,['需求确认','环境部署','客户验收'])):
            check(t[1]==title and not t[3] and t[5]==1, 'task')
            check(dt.datetime.fromisoformat(t[4])==dt.datetime(2027,1,i+4,10),'due')
        check((pid,'zhangsan',0) in members,'membership')
        check((flow[1][0],'zhangsan') in assigned,'assignment')
    other=[(t[1],t[2],t[5]) for t in tasks if t[2] not in seen]
    check(other==[('浏览器验收-046',1,1),('浏览器二次验收-046',1,1)], 'browser tasks')
    return dict(outcome='PASS',mode='ro',quick_check='ok',projects=projects,tasks=tasks,
                members=members,assigned=assigned,uncertain_project=lost[0][0],unexpected_writes=0)

if __name__=='__main__':
    print(json.dumps(run(sys.argv[1],int(sys.argv[2])),ensure_ascii=False,indent=2))
