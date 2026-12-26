import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";
import { FolderOpen, FileJson, Copy } from "lucide-react";
import "./evidence-panel.css";

const states = {
  VERIFIED: "业务已核验", RECONCILED: "对账找回", PARTIAL: "部分核验",
  REJECTED: "已拒绝", UNKNOWN: "结果未知", CONFLICT: "证据冲突",
};
const labels: Record<string,string> = {
  REQUEST_MISMATCH:"请求号错配", DUPLICATE_EVENT:"关键事件重复", ENTITY_MISMATCH:"对象错配",
  VALUE_MISMATCH:"读值与预期不符", CONTRADICTORY_OUTCOME:"执行结果矛盾", NO_INTENT:"缺少原始目标",
  NO_READBACK:"缺少应用回读", NO_INDEPENDENT_RECORD:"缺少独立记录", NO_CONFIRMED_EFFECT:"缺少成功回执",
  DISPATCH_UNKNOWN:"原始回执 UNKNOWN，独立结果相符",
  browser:"网页", api:"接口", app:"应用", desktop:"桌面", kernel:"内核事件", etw:"ETW",ledger:"独立记录",
  activate:"激活", home:"打开首页", read:"读取", fill:"填写", expect:"核对", press:"按键", select:"选择", check:"勾选",
};
type Row = {operation:string;requests:string[];entity:string;expected:string;status:keyof typeof states;reasons:string[];sources:string[];signals:number};
type Report = {schema:"agentos.review.v1";rows:Row[];eventCount:number;config?:unknown};
type Graph = {schema:"agentos.discovery.graph.v1";origin:string;nodes:number;edges:number;fields:number;
  observed:number;candidates:number;ready:boolean;effects:{phase:string;method:string;route:string;width:number}[];
  steps:{op:string;from:string;to:string;target:string;outcome:string}[]};
const translate=(s:string)=>labels[s]||s;
function Workflow({graph:g}:{graph:Graph}){
 return <section className="panel sp-card">
  <h2>页面关系图</h2>
  <p>{g.origin} · {g.nodes} 个页面状态 · {g.edges} 次转换 · {g.fields} 条字段记录</p>
  <p>在 {g.candidates} 个候选控件中，实际操作过 {g.observed} 个。{g.ready?"已生成候选流程，使用前请检查影响。":"暂不能自动生成，请检查原始轨迹。"}</p>
  <ol className="evi-steps">{g.steps.map((s,i)=><li key={i}>
   <code>{s.from} → {s.to}</code><span>{translate(s.op)} {s.target}</span>
  </li>)}</ol>
  {g.edges>100&&<p>仅展示前 100 次转换。</p>}
  <h3>页面产生的请求</h3>
  <p>登录与业务分开列出。最多显示 50 条可能改变数据的请求。</p>
  {g.effects.map((e,i)=><p key={i}>{e.phase==="login"?"登录":"业务"} · <code>{e.method} {e.route}</code> · {e.width} 个可见字段</p>)}
 </section>
}
export function EvidencePanel(){
 const [path,setPath]=useState(""), [loading,setLoading]=useState(false);
 const [report,setReport]=useState<Report|Graph|null>(null),[message,setMessage]=useState("");
 const [needsReview,setNeedsReview]=useState(false);
 function reset(x:string){setPath(x);setReport(null);setMessage("");setNeedsReview(false)}
 async function load(pick:boolean){
  setLoading(true);setMessage("");
  try{
   const p=pick?await invoke<string|null>("choose_business_pack"):path.trim();
   if(!p)return;
   reset(p);setReport(await invoke<Report|Graph>("review_business_evidence",{path:p}));
  }catch(e){setReport(null);setMessage(typeof e==="string"?e:"无法读取文件。请选择页面关系图或联合核验记录。")}
  finally{setLoading(false)}
 }
 async function copy(config:unknown){
  try{await navigator.clipboard.writeText(JSON.stringify(config,null,2));setMessage("已复制只读核验 MCP 配置。")}
  catch{setMessage("复制失败，请检查剪贴板权限。")}
 }
 const rows=report?.schema==="agentos.review.v1"?report.rows:[];
 const pending=rows.filter(r=>r.status!=="VERIFIED");
 const shown=needsReview?pending:rows;
 return <div className="sp-business sp-evidence" aria-busy={loading}>
  <section className="panel sp-card">
   <header className="panel-heading"><div><h2>查看发现与核验结果</h2>
    <p>选择页面关系图或联合核验记录。只读本机文件，不访问网站，也不重试操作。</p></div>
    <button className="primary" disabled={loading} onClick={()=>void load(true)}><FolderOpen size={16}/>选择记录</button>
   </header>
   <form className="sp-input" onSubmit={e=>{e.preventDefault();if(path.trim()&&!loading)void load(false)}}>
    <label><FileJson size={16}/><input aria-label="核验文件路径" value={path} placeholder="graph.json 或 evidence.json 的完整路径" disabled={loading} spellCheck={false} onChange={e=>reset(e.target.value)}/></label>
    <button disabled={loading||!path.trim()}>读取记录</button>
   </form>
   <div role="status">{loading?"正在核对…":message}</div>
  </section>
  {report?.schema==="agentos.discovery.graph.v1"&&<Workflow graph={report}/>}
  {report?.schema==="agentos.review.v1"&&<section className="panel sp-card">
    <header className="panel-heading"><div><h2>{rows.length} 笔操作 · {report.eventCount} 条事件</h2>
     <p>已完整核验 {rows.length-pending.length} 笔 · 通过对账找回 {rows.filter(x=>x.status==="RECONCILED").length} 笔</p></div>
     {report.config!=null&&<button onClick={()=>void copy(report.config)}><Copy size={15}/>复制核验 MCP 配置</button>}
    </header>
    <p>只按文件内的记录核对。系统活动只能提供线索。原始结果未知时，请先查账，勿重复提交。</p>
    <label className="evi-filter"><input type="checkbox" checked={needsReview} onChange={e=>setNeedsReview(e.target.checked)}/>只看未完整核验的操作（{pending.length}）</label>
    {shown.slice(0,200).map(row=><article key={row.operation} className="evi-row">
      <div><strong>{row.entity}</strong> <span data-state={row.status}>{states[row.status]}</span></div>
      <p>预期值 <code>{row.expected}</code></p>
      <p>{row.sources.map(translate).join(" · ")}　{row.reasons.map(translate).join("，")}</p>
      <small>操作号 {row.operation}　请求号 {row.requests.join("、")}</small>
    </article>)}
    {shown.length>200&&<p>只显示前 200 笔。使用核验 MCP 按操作号查询全部记录。</p>}
  </section>}
 </div>
}
