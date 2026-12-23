// Adapted from the 0.2.2 Browser Bridge active-tab dispatch. Lab transport only.
importScripts('scope.js')
async function choose() {
  const [tab]=await chrome.tabs.query({active:true,lastFocusedWindow:true})
  return tab
}
async function dispatch(cmd) {
  if(!BridgeScope.validates(cmd))return {status:'INVALID'}
  const tab=await choose()
  const denied=reason=>({status:'NOT_AUTHORIZED',authorized:false,reason})
  if(!tab?.id || !await BridgeScope.accepts(tab.url))return denied('SCOPE')
  if((await chrome.storage.local.get({paused:false})).paused)return denied('PAUSED')
  try {
    const value=await chrome.tabs.sendMessage(tab.id,cmd,{frameId:0})
    const after=await choose()
    if(!value||tab.id!==after?.id||tab.url!==after.url)return denied('PAGE_CHANGED')
    if((await chrome.storage.local.get({paused:false})).paused)return denied('PAUSED')
    return {...value,extension:chrome.runtime.getManifest().version,worker:'0.2.8'}
  }catch {return {status:'NOT_READY',authorized:false}}
}
chrome.runtime.onInstalled.addListener(()=>{})
