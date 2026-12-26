// Local synthetic accounts only. Run once in a fresh private lab directory.
import fs from 'node:fs';
import {randomBytes} from 'node:crypto';
const origin='http://127.0.0.1:18463', file='accounts.local.json';
if (fs.existsSync(file)) throw Error('existing lab');
const users=['aosowner','zhangsan','outsider'].map(username=>({username,password:randomBytes(24).toString('hex')}));
fs.writeFileSync(file,JSON.stringify(users),{flag:'wx',mode:0o600});
for(const user of users){
 const r=await fetch(origin+'/api/v1/register',{method:'POST',redirect:'error',headers:{'content-type':'application/json'},body:JSON.stringify({...user,email:user.username+'@example.invalid',language:'en'})});
 const data=await r.json();
 console.log(user.username,r.status,data.id||data.code);
 if(!r.ok)throw Error('registration failed');
}
