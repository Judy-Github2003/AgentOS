// Offline stdio verifier for local acceptance archives. Does not start a browser.
import {spawnSync} from 'node:child_process';
import {readFileSync} from 'node:fs';
import {resolve,join} from 'node:path';
import {createHash} from 'node:crypto';
import {fileURLToPath} from 'node:url';
import assert from 'node:assert/strict';
const dir=fileURLToPath(new URL('.',import.meta.url));
const archive=resolve(process.argv[2]||dir);
const exe=join(resolve(process.argv[3]||join(archive,'..','AgentOS-MCP-Console-0.5.4')),'AgentOS-Business.exe');
const file=join(archive,'review','evidence.json');
const sha=f=>createHash('sha256').update(readFileSync(f)).digest('hex');
const summary=JSON.parse(readFileSync(join(archive,'review','summary.json')));
assert.equal(sha(exe),summary.components['AgentOS-Business.exe'],'业务进程版本与本次存档不符');
const input=[
 {id:1,method:'initialize',params:{protocolVersion:'2025-06-18',capabilities:{},clientInfo:{name:'review',version:'0.5.4'}}},
 {method:'notifications/initialized'},
 {id:2,method:'tools/list',params:{}},
 {id:3,method:'tools/call',params:{name:'evidence.review',arguments:{}}}
].map(r=>JSON.stringify({jsonrpc:'2.0',...r})).join('\n')+'\n';
const res=spawnSync(exe,['serve','--pack',file,'--digest',sha(file)],{input,encoding:'utf8',windowsHide:true,timeout:15000});
assert.equal(res.status,0,'无法启动本机核验 MCP');
const replies=res.stdout.trim().split(/\r?\n/).map(x=>JSON.parse(x));
assert.equal(replies[1].result.tools[0].name,'evidence.review');
const report=replies[2].result.structuredContent;
const names={VERIFIED:'已核验',RECONCILED:'对账找回',CONFLICT:'证据冲突',PARTIAL:'部分核验',UNKNOWN:'结果未知',REJECTED:'已拒绝'};
console.log('AgentOS   /   '+replies[0].result.serverInfo.version+'   /   本地核验 MCP\n');
console.log('重新读取 '+report.eventCount+' 条事件，共 '+report.rows.length+' 笔操作。此次没有连接测试站点。\n');
for(const r of report.rows)console.log('  '+names[r.status]+'   '+r.entity+'  ·  '+r.operation+(r.originalUnknown?'  ·  原始回执 UNKNOWN':''));
console.log('\n对账找回表示独立记录符合预期。保留原始未知状态，不重试。');
assert.deepEqual(report.counts,summary.counts,'结果与交付时的汇总不一致');
