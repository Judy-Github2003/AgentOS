// Independent OS process, read-only connection. Never query Kanboard's users or settings.
const {DatabaseSync}=require('node:sqlite'), path=require('node:path');
const data=path.join(process.env.LOCALAPPDATA,'AgentOS-Discovery-Lab','integration-028','kanboard-1.2.58','data','db.sqlite');
const db=new DatabaseSync(data,{readOnly:true});
db.exec('PRAGMA query_only=ON');
const rows=db.prepare("SELECT t.id,t.title,t.reference FROM tasks t JOIN projects p ON p.id=t.project_id WHERE p.id=1 AND p.identifier='AGENTOS028' AND t.reference=? ORDER BY t.id LIMIT 2").all(process.argv[2]);
console.log(JSON.stringify(rows));db.close();
