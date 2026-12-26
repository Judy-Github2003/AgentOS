// Test fixture only, never installed as part of the browser service.
// Prepare a fresh isolated context with a synthetic test account through the login page.
const fs=require('node:fs'),{chromium}=require('playwright-core');
const launch=chromium.launch.bind(chromium);
const origin='http://127.0.0.1:18463';
chromium.launch=async(options)=>{
 const browser=await launch(options);
 const make=browser.newContext.bind(browser);
 browser.newContext=async(settings)=>{
  const ctx=await make(settings);
  const [user]=JSON.parse(fs.readFileSync('accounts.local.json'));
  if(user.username!=='aosowner')throw Error('lab credentials only');
  const p=await ctx.newPage();
  await p.route('**/*',r=>new URL(r.request().url()).origin===origin?r.continue():r.abort());
  await p.goto(origin);
  await p.getByRole('textbox',{name:/username/i}).fill(user.username,{timeout:6000});
  await p.locator('input[type=password]').fill(user.password);
  await p.getByRole('button',{name:'Login',exact:true}).click({timeout:6000});
  await p.waitForURL(u=>u.origin===origin&&!u.pathname.includes('login'),{timeout:8000});
  await p.waitForTimeout(1400);
  await p.close();
  ctx.on('response',res=>{
    const u=new URL(res.url());
    if(u.origin===origin&&u.pathname.startsWith('/api/')&&!/login|auth|token/.test(u.pathname)){
      fs.appendFileSync('responses.jsonl',JSON.stringify({method:res.request().method(),path:u.pathname,status:res.status()})+'\n')
    }
  });
  // Inject a controlled label-only change in a fresh test profile. No edits to the app or server.
  if(process.env.LAB_CHANGE)await ctx.addInitScript(mode=>{
    const observer=new MutationObserver(()=>{
      for(const el of document.querySelectorAll('textarea[placeholder="Add a task…"]')){
        if(el.dataset.labChanged)continue;
        el.dataset.labChanged='1';
        el.setAttribute('aria-label','New task title');
        el.setAttribute('placeholder','New task title');
        if(mode==='ambiguous')el.after(el.cloneNode(true));
      }
    });observer.observe(document,{subtree:true,childList:true});
  },process.env.LAB_CHANGE);
  return ctx
 };
 return browser
};
