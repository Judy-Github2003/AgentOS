(() => {
  'use strict'
  if(window!==window.top)return
  chrome.runtime.onMessage.addListener((cmd,sender,reply)=>{
    if(sender.id!==chrome.runtime.id||!BridgeScope.validates(cmd))return false
    read(cmd).then(reply,()=>reply({status:'UNKNOWN',authorized:false}))
    return true
  })
  async function read({tool}) {
    const href=location.href
    const board=document.querySelector('.public-board #board-container table#board:not([data-save-url]):not([data-task-creation-url])')
    const denied={status:'NOT_AUTHORIZED',authorized:false,reason:'BOARD_REQUIRED'}
    if(!board||document.querySelector('input[type=password]')||!await BridgeScope.accepts(href)||location.href!==href)return denied
    const status={status:'OK',authorized:true,reader:'0.2.8',page:'PUBLIC_BOARD'}
    if(tool==='browser_status')return status
    const columns=[],tasks=[],ids=new Set()
    const visible=el=>el?.checkVisibility({visibilityProperty:true,opacityProperty:true})&&el.getClientRects().length>0
    let partial=false
    for(const row of board.querySelectorAll('tr.board-swimlane')) {
      const headers=row.previousElementSibling
      for(const list of row.querySelectorAll('.board-task-list.board-column-expanded')) {
        const column=Number(list.dataset.columnId)
        const header=headers?.querySelector('th[data-column-id="'+column+'"]')
        const total=header?.querySelector('.board-column-collapsed [id^="task-number-column-"]')?.lastChild?.textContent?.trim()
        const expected=/^\d+$/.test(total)?Number(total):null
        const begin=tasks.length
        for(const card of list.querySelectorAll('.task-board')) {
          const key=card.querySelector('.task-board-header a')
          const title=card.querySelector('.task-board-title a')
          const id=Number(key?.textContent.trim().match(/^#(\d+)$/)?.[1])
          if(!visible(key)||!visible(title)||!title.innerText.trim()||!Number.isSafeInteger(id)||ids.has(id)){
            partial=true
            continue
          }
          ids.add(id)
          tasks.push({id,column,title:title.innerText.trim()})
        }
        const observed=tasks.length-begin
        columns.push({column,expected,observed})
        if(expected!==observed||!Number.isSafeInteger(column))partial=true
      }
    }
    if(!columns.length||tasks.length!==board.querySelectorAll('.task-board').length)partial=true
    return {...status,status:partial?'PARTIAL':'OK',columns,tasks}
  }
})()
