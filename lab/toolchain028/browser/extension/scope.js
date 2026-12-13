// Adapted from the 0.2.2 Browser Bridge scope. No URL/selector/script arguments.
globalThis.BridgeScope=Object.freeze({
  async accepts(href) {
    if (!href) return false
    const u=new URL(href)
    if(u.origin!=='http://127.0.0.1:18285'||u.hash||u.username||u.password)return false
    const bytes=await crypto.subtle.digest('SHA-256',new TextEncoder().encode(href))
    const pin=Array.from(new Uint8Array(bytes),v=>v.toString(16).padStart(2,'0')).join('')
    return pin==='__BOARD_SHA256__'
  },
  validates(cmd) {
    return !!cmd && Object.keys(cmd).sort().join(',')==='args,tool' &&
      ['browser_status','board_read'].includes(cmd.tool) &&
      !!cmd.args && typeof cmd.args==='object' && !Array.isArray(cmd.args) && Object.keys(cmd.args).length===0
  }
})
