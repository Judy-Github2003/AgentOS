// Reviewed intent bindings for this benchmark only. No URL or route names.
import fs from 'node:fs';
const catalog=JSON.parse(fs.readFileSync(process.argv[2]));
const select=[];
function pick(summary,name,description,fields=[],required=[]){
  const hits=catalog.operations.filter(o=>o.summary===summary&&!o.deprecated);
  if(hits.length!==1)throw Error('ambiguous or missing '+summary);
  select.push({id:hits[0].id,name,description,fields,required})
}
pick('Get all projects a user has access to','project.list','查询当前用户可访问的项目',['query_s']);
pick('Creates a new project','project.create','在当前账户中新建项目',['body_title'],['body_title']);
pick('Create a task','task.create','在指定项目新增任务，截止日期使用 RFC 3339',['body_title','body_due_date'],['body_title','body_due_date']);
pick('Add a user to a project','project.share','按用户名向指定用户开放项目，使用服务的默认只读权限',['body_username'],['body_username']);
pick('Get users on a project','project.members','查询项目成员及其权限');
pick('Add a new assignee to a task','task.assign','将指定用户添加为任务负责人',['body_user_id'],['body_user_id']);
pick('Get all assignees for a task','task.assignees','查询指定任务的负责人');
pick('Get tasks','task.list','按服务端过滤表达式读取任务',['query_filter','query_per_page','query_page']);
fs.writeFileSync(process.argv[3],JSON.stringify(select,null,2),{flag:'wx'});
