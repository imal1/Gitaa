const catalog={"Gitaa":[["关于 Gitaa","about",""],["设置…","settings","⌘,"],["Git 全局设置…","globalGit",""],["外部工具…","tools",""],["网络设置…","networkSettings",""],["命令历史","commands","⇧⌘L"],null,["隐藏 Gitaa","hide","⌘H"],["退出 Gitaa","quit","⌘Q"]],"文件":[["新建标签页","home","⌘T"],["打开仓库…","open","⌘O"],["克隆仓库…","clone","⇧⌘O"],["新建仓库…","create","⌘N"],["添加工作副本","add",""],["打开最近的仓库","recent",""],["关闭标签页","closeTab","⌘W"]],"编辑":[["撤销","undo","⌘Z"],["重做","redo","⇧⌘Z"],null,["剪切","cut","⌘X"],["复制","copy","⌘C"],["粘贴","paste","⌘V"],["全选","selectAll","⌘A"],["复制提交 ID","copyId","⇧⌘C"],["查找提交","search","⌘F"]],"显示":[["文件状态","status","⌘1"],["历史记录","history","⌘2"],["搜索","search","⌘3"],["跳转到提交…","jump","⌘J"],["与其他版本比较…","compareTo",""],["浏览提交全部文件","viewTree",""],["提交统计","commitInfo",""],["验证提交签名","verifyCommit",""],["刷新","refresh","⌘R"],["切换侧边栏","toggleSidebar","⌥⌘S"],["历史记录列宽…","columnSettings",""],["上一个标签页","prevTab","⇧⌘["],["下一个标签页","nextTab","⇧⌘]"],null,["跟随系统","theme:system",""],["浅色","theme:light",""],["深色","theme:dark",""]],"仓库":[["仓库设置…","repoSettings",""],["选择 OpenPGP 签名密钥…","signingKey",""],["仓库信息","repoInfo",""],["管理远程仓库…","remotes",""],null,["提交…","prepareCommit","⌘K"],["提交当前更改","commit","⌘↩"],["推送…","push","⌘P"],["拉取…","pull","⇧⌘P"],["抓取…","fetch","⇧⌘F"],["检出 / 更新…","checkout",""],["分支…","branch","⌘B"],["合并…","merge","⇧⌘M"],["标签…","tag",""],["贮藏…","stash","⇧⌘S"],["变基…","rebase",""],["交互式变基…","interactive",""],["重置到提交…","reset",""],["继续操作","continue",""],["跳过当前提交","skip",""],["终止操作","abort",""]],"操作":[["在 Finder 中显示","finder",""],["打开终端","terminal",""],["打开文件","openFile",""],["快速查看","quick",""],["外部差异工具","externalDiff",""],null,["切换暂存状态","toggleStage","⌘S"],["暂存所选","stage",""],["取消暂存","unstage",""],["处理所选差异行","applyLines",""],["处理整个差异块","applyHunk",""],["丢弃所选更改…","discard",""],["忽略…","ignore",""],["停止跟踪…","untrack",""],["解决冲突…","resolve",""],["重新打开冲突…","reopenConflict",""],["打开外部合并工具…","externalMerge","⌘D"],["文件历史","fileLog",""],["逐行追溯","blame",""],["创建补丁…","createPatch",""],["应用补丁…","applyPatch",""]],"工具":[["Git Flow…","flow",""],["Git LFS…","lfs",""],["子模块…","submodule",""],["子树…","subtree",""],["工作树…","worktree",""],["归档…","archive",""],["二分查找…","bisect",""],["Mercurial…","hg",""],null,["托管账户…","accounts",""],["创建远程仓库…","newRemote",""],["创建拉取请求…","pr",""],["查看拉取请求…","prs",""],["打开远程网站","web",""],["SSH 密钥…","ssh",""],["自定义操作…","custom",""]],"窗口":[["最小化","minimize","⌘M"],["切换全屏","fullscreen",""]],"帮助":[["使用帮助","help",""],["Git 文档","gitDocs",""],["诊断外部工具","diagnose",""],["安装外部工具…","installGuide",""]]}

const labels=Object.fromEntries(Object.values(catalog).flat().filter(Boolean).map(([t,k])=>[k,t.replace('…','')]))
const pop=$('#pop'),sheet=$('#sheet')
let toastTimer,onApply=null,opener=null,popOrigin=null,popPoint=null,popKind='',sheetPrev=null
function toast(text,i='check'){clearTimeout(toastTimer);$('#toast').innerHTML=icon(i,16)+esc(text);$('#toast').hidden=false;toastTimer=setTimeout(()=>$('#toast').hidden=true,2700)}
function record(title,note='',repo=r){repo.log.unshift({title,note,time:new Date().toTimeString().slice(0,8)});repo.log.length=Math.min(100,repo.log.length)}
function good(text,detail=''){record(text,detail);paint();toast(text)}
function notice(t,detail){modal(t,`<p>${esc(detail)}</p>`,null,'知道了')}
function trouble(text,key){
 const field=key&&sheet.querySelector('[name="'+key+'"]')
 if(field){field.setAttribute('aria-invalid','true');field.focus()}
 $('#err').textContent=text
 return false
}
function field(name,label,val='',type='text',extra=''){
 const input=Array.isArray(type)?`<select name="${name}" ${extra}>${opt(type,val)}</select>`:type==='textarea'?`<textarea name="${name}" ${extra}>${esc(val)}</textarea>`:`<input name="${name}" type="${type}" value="${esc(val)}" autocomplete="off" ${extra}>`
 return `<label class="field"><span>${label}</span>${input}</label>`
}
const tick=(name,label,on=false)=>`<label><input type="checkbox" name="${name}" ${on?'checked':''}>${label}</label>`
const wrap=(html)=>`<div class="group">${html}</div>`
const fold=(name,html)=>`<details><summary>${name}</summary><div class="stack">${html}</div></details>`
const note=s=>`<p class="small">${esc(s)}</p>`
function values(root){
 const data={}
 root.querySelectorAll('[name]').forEach(el=>data[el.name]=el.type==='checkbox'?el.checked:el.value.trim())
 return data
}
function modal(title,html,fn,ok='确定',options={}){
 hidePop()
 if(!sheet.open){opener=document.activeElement?.closest('[data-act]')?.dataset.act||document.activeElement?.id}
 sheet.className=options.wide?'wide':''
 sheet.innerHTML=`<div class="sheethead row between"><h2 id="sheetTitle">${esc(title)}</h2>${ic('dismiss','close','关闭')}</div><div class="sheetbody">${html}<div class="error" id="err" role="alert"></div></div><div class="sheetfoot">${options.extra||''}<div class="fill"></div>${fn?btn('dismiss','取消','secondary'):''}${btn('accept',esc(ok),options.danger?'danger':'primary')}</div>`
 onApply=fn
 if(!sheet.open)sheet.showModal()
 const el=sheet.querySelector('input:not([type=checkbox]),textarea,select')||sheet.querySelector(options.danger?'[data-act=dismiss]':'[data-act=accept]')
 el?.focus({preventScroll:true})
}
function dismiss(){
 if(!sheet.open)return
 sheet.close();onApply=null
 const original=$$('[data-act]').find(el=>el.dataset.act===opener)
 ;(original||$('.tab.on button')||$('#restore'))?.focus({preventScroll:true})
}
function accept(){
 const fn=onApply
 if(!fn){dismiss();return}
 $$('[aria-invalid]').forEach(el=>el.removeAttribute('aria-invalid'))
 $('#err').textContent=''
 const result=fn(values(sheet))
 if(result!==false&&fn===onApply)dismiss()
}
function confirmIt(title,desc,ok,fn,warning=true){
 modal(title,`<p>${esc(desc)}</p>`,()=>{dismiss();fn()},ok,{danger:warning})
}
function hidePop(){pop.hidden=true}
function menu(entries,at,heading=''){
 if(at?.getBoundingClientRect){let p=at.getBoundingClientRect();popPoint=[p.left,p.bottom+4];popOrigin=at}
 else if(Array.isArray(at))popPoint=at
 let [x,y]=popPoint||[innerWidth/2,innerHeight/3]
 pop.innerHTML=(heading?`<div class="cap">${esc(heading)}</div>`:'')+entries.map(v=>{
 if(!v)return '<hr>'
 let [t,key,shortcut='',off=false]=v
 return btn(key,`<span class="fill od-truncate">${esc(t)}</span>${shortcut==='>'?icon('right',13):`<small>${esc(shortcut)}</small>`}`,'',t,off)
 }).join('')
 pop.hidden=false
 pop.style.left=Math.max(6,Math.min(x,innerWidth-pop.offsetWidth-8))+'px'
 pop.style.top=Math.max(6,Math.min(y,innerHeight-pop.offsetHeight-8))+'px'
 pop.scrollTop=0
 pop.querySelector('button:enabled')?.focus({preventScroll:true})
}
const flag=(v,t)=>(v?'✓  ':'　 ')+t
function menulist(keys){return keys.map(x=>!x?null:Array.isArray(x)?x:[labels[x]||x,x,'',disabled(x)])}
function showMenu(key,at){
 let a=key.split(':')[0],v=key.slice(a.length+1)
 const basic={
 appmenu:Object.keys(catalog).map(t=>[t,'sub:'+t,'>']),
 tabs:tabs.map((q,i)=>[flag(!home&&r===q,q.tab),'tab:'+i]).concat([['新标签页','home','⌘T']]),
 recent:library.map((q,i)=>[q.path,'openBook:'+i]),
 appearance:[...['跟随系统','浅色','深色'].map(t=>[flag(prefs.look===t,t),'theme:'+({'跟随系统':'system','浅色':'light','深色':'dark'})[t]]),null,...['标准','透亮','降低透明度'].map(t=>[flag(prefs.material===t,t),'glass:'+t])],
 layout:[[flag(!prefs.tree,'列表视图'),'flat'],[flag(prefs.tree,'树状视图'),'tree'],null,[flag(!folderSort,'按文件状态排序'),'byStatus'],[flag(folderSort,'按名称排序'),'byName'],null,...['上下分栏','单列表','自动调整'].map(t=>[flag(prefs.stage===t,t),'mode:'+t])],
 diffMenu:[[flag(prefs.spaces,'忽略空白更改'),'togglePref:spaces'],[flag(prefs.whitespace,'显示空白字符'),'togglePref:whitespace'],[flag(prefs.wrap,'自动换行'),'togglePref:wrap'],null,['字号和上下文…','diffPrefs'],['逐行追溯','blame'],['外部差异工具','externalDiff']],
 recentMsg:[...r.history.slice(0,7).map(c=>[c.msg,'msg:'+c.id]),['清空说明','clearMsg']],
 fileMenu:menulist([...(working()?['toggleStage','stage','unstage','discard','ignore','untrack',['贮藏所选文件…','stashFile'],'resolve','reopenConflict']: [['还原到此版本…','restoreFile'],['导出此版本…','exportFile']]),null,'openFile','quick','finder','externalDiff','fileLog','blame','createPatch',['复制路径','copyPath']]),
 lineMenu:menulist([['复制所选行','copyLines'],['暂存所选行','lineStage','',!working()||group==='staged'||r.hg||prefs.spaces],['取消暂存所选行','lineUnstage','',!working()||group!=='staged'||r.hg||prefs.spaces],['丢弃所选行…','lineDiscard','',!working()||r.hg||prefs.spaces],['反向应用所选行…','reverse','',prefs.spaces||r.hg],null,'applyHunk','diffMenu']),
 revMenu:menulist(['checkout','branch','tag','merge','rebase','interactive',['拣选提交…','cherry'],['反向提交…','revert'],'reset',null,'compareTo','viewTree','commitInfo','verifyCommit',['显示完整历史','resetPath'],'copyId','createPatch','archive']),
 branchMenu:menulist([['检出分支','checkoutNow'],['跟踪远程分支…','track'],'pull','push',['从此创建分支…','branch'],['查看分支历史','refHistory'],'compareTo','merge','rebase',null,['重命名…','renameBranch'],['删除分支…','deleteBranch'],'pr',['复制分支名','copyRef'],['分支详情','refDetail']]),
 tagMenu:menulist(['checkout',['查看历史','refHistory'],['验证标签签名','verifyTag'],['推送标签…','push'],['删除标签…','deleteTag'],['复制标签名','copyRef']]),
 remoteMenu:menulist([['复制远程地址','copyRemote'],'fetch','pull','push','remotes']),
 stashMenu:[['查看内容','inspectStash'],['应用','applyStash'],['弹出','popStash'],['删除…','dropStash']],
 tabMenu:[['重命名…','renameTab'],['复制仓库路径','tabCopy'],['在访达中显示','tabFinder'],['打开终端','tabTerminal'],null,['向左移动','tabLeft','',navTarget?.j===0],['向右移动','tabRight','',navTarget?.j===tabs.length-1],['关闭其他标签页','tabOnly'],['关闭右侧标签页','tabCloseRight'],['关闭','closeTab:'+navTarget?.j]],
 bookMenu:[['打开仓库','openBook:'+navTarget?.j],['仓库信息','bookInfo'],['重命名或分组…','bookEdit'],['按名称排序','sortBook'],['查看远程','bookWeb'],['复制仓库路径','bookCopy'],['在访达中显示','bookFinder'],['打开终端','bookTerminal'],['移除书签…','bookRemove']]
 }
 if(a==='sub'){let items=catalog[v].map(item=>item?[item[0],item[1],item[2],disabled(item[1])]:null);if(v==='工具')items.push(...customs.map((c,j)=>[c.name,'run:'+j,'⌥⌘'+c.shortcut]));menu([['‹  操作菜单','appmenu'],null,...items],at,v);return true}
 if(basic[a]){menu(basic[a],at,a==='appearance'?'外观与液态玻璃':'');return true}
 return false
}
let folders=[],hosting=['GitHub','GitHub Enterprise','GitLab','GitLab 自建','Bitbucket Cloud','Bitbucket Server','Azure DevOps'],remoteAccount=0
let hosted=['Gitaa','gitaa-web','design-kit','gitaa-docs']
function remoteUrl(n){return 'https://example.org/'+(accounts[remoteAccount]?.org||'team')+'/'+n+'.git'}
function bookList(){
 const local=home==='home'
 const list=local?library:accounts.length?hosted.map(name=>({name,path:remoteUrl(name)})):[]
 const q=folderQ.trim().toLowerCase()
 let arr=list.map((b,j)=>[b,j]).filter(([b])=>(!local||activeFolder==='全部'||(b.folder||'未分组')===activeFolder)&&`${b.tab||b.name} ${b.path}`.toLowerCase().includes(q))
 return arr.map(([b,j])=>`<div class="book row hot" data-book="${j}" role="button" tabindex="0" data-act="${local?'openBook':'cloneBook'}:${j}"><div class="kind">${icon(local?'folder':'cloud')}</div><div class="fill"><h3 class="od-truncate">${esc(b.tab||b.name)}</h3><small class="od-truncate">${esc(b.path)}</small></div><span class="count">${esc(local?b.hg?'Mercurial':'Git':accounts[remoteAccount]?.service)}</span>${local?btn('openBook:'+j,'打开','secondary')+ic('moreBook:'+j,'more','管理书签'):ic('url:'+j,'copy','复制地址')+btn('cloneBook:'+j,'克隆','secondary')}</div>`).join('')||blank(local?'folder':'cloud',q?'没有匹配的仓库':local?'将仓库文件夹拖到这里':'此处没有远程仓库',btn(local?'add':'accounts',local?'添加工作副本':'管理账户','link'))
}
let sourceURL=''
function browser(){
 const local=home==='home',title={home:'本地仓库',remote:'远程仓库',clone:'克隆仓库',add:'添加工作副本',create:'新建仓库'}[home]
 if(local||home==='remote')return `<div id="browser"><div class="wrap"><div class="row between"><h1>${title}</h1>${btn(local?'create':'newRemote',icon('plus')+'新建仓库','primary')}</div>
 <div class="browserTools">${finder('folderQ',folderQ,'搜索仓库名称或路径')}${local?sel('activeFolder',['全部','未分组',...folders],activeFolder,'书签分组'):sel('account',accounts.map(a=>a.name),accounts[remoteAccount]?.name,'托管账户')}${btn(local?'folder':'accounts',local?'新建分组':'管理账户','secondary')}<div class="fill"></div>${ic('refresh','refresh','刷新列表')}</div>
 <div id="bookList">${bookList()}</div></div></div>`
 return `<div id="browser"><div class="wrap inputs"><h1>${title}</h1><div class="group">${home==='clone'?field('url','源地址 *',sourceURL,'text','placeholder="https://example.org/team/repo.git"'):''}${field('path',home==='add'?'工作副本路径 *':'目标路径 *',sourceURL?'/Users/demo/Projects/'+sourceURL.split('/').pop().replace(/\\.git$/,''):'','text','placeholder="/Users/demo/Projects/Gitaa"')}${field('name','书签名称','','text','placeholder="默认使用目录名"')}${field('folder','分组','未分组',['未分组',...folders])}${field('vcs','仓库类型','Git',['Git','Mercurial'])}
 ${home!=='add'?field('branch',home==='create'?'初始分支':'检出分支','main')+tick('bare','创建裸仓库')+(home==='clone'?tick('recursive','递归克隆子模块')+tick('shallow','仅克隆最新版本')+tick('open','完成后打开仓库',prefs.open):''):''}
 <div class="error" id="bookErr"></div><div class="row">${note('仅使用示例数据，不会写入磁盘。')}<div class="fill"></div>${btn('home','取消','secondary')}${btn('makeBook',title,'primary')}</div></div></div></div>`
}
function resetView(){
 navQ=query=fileQ=focusPath=activeNav='';scope='所有分支';fileFilter='全部文件';fullDiff=blaming=work=openSide=showFileSearch=false;choice=0;group=r.pending.length?'pending':'staged';marked=[];navTarget=null;r.second=''
}
function switchRepo(repo){
 if(!repo)return
 if(!repo.trusted&&prefs.trust)return confirmIt('信任这个仓库？',repo.path+' 的本地配置和钩子可能运行程序。请核对完整路径。','信任并打开',()=>{repo.trusted=true;switchRepo(repo)},false)
 if(!tabs.includes(repo))tabs.push(repo)
 r=repo;home='';resetView();paint(false)
}
function goHome(key){
 openSide=false;home=key;folderQ='';activeFolder='全部';if(key!=='clone')sourceURL=''
 paint(false)
}
function makeBook(){
 let d=values($('#browser')),err=$('#bookErr')
 if(home==='clone'&&!/^(https?:\/\/|ssh:\/\/|git@|\/).+/.test(d.url))return err.textContent='请输入有效的 HTTPS、SSH 或本地仓库地址。'
 if(!d.path||!d.path.startsWith('/')||d.path==='/')return err.textContent='请输入完整目录路径，例如 /Users/demo/Projects/Gitaa。'
 let old=library.find(q=>q.path===d.path)
 if(old){if(home==='add')return switchRepo(old);return err.textContent='目标目录已存在，请更换路径。'}
 let b=newRepo(d.name||d.path.split('/').filter(Boolean).pop(),d.vcs==='Mercurial',home==='create');b.path=d.path;b.folder=d.folder;b.bare=d.bare;b.trusted=home==='create'
 if(d.branch){b.refs[d.branch]=b.refs[b.branch];if(b.branch!==d.branch)delete b.refs[b.branch];b.branch=d.branch}
 if(d.url)b.url=d.url
 if(d.shallow)b.history=b.history.slice(0,1)
 if(d.recursive)b.modules.push('shared')
 if(b.bare){b.page='history';b.staged=[];b.pending=[]}
 library.push(b)
 if(home==='clone'&&!d.open){goHome('home');toast('已克隆到本地书签');return}
 switchRepo(b)
}
function closeTabs(list){
 const act=()=>{for(const q of list){let j=tabs.indexOf(q);if(j>=0)tabs.splice(j,1)}
 if(!tabs.length)goHome('home');else if(list.includes(r))switchRepo(tabs[0]);else paint()}
 if(list.some(q=>q.draft))return confirmIt('关闭含有草稿的标签页？','提交说明仍会保留在该仓库中。','关闭',act,false)
 act()
}
function bookAction(a,v,at){
 const j=Number(v),idx=navTarget?.j,b=library[idx],t=tabs[idx]
 switch(a){
 case 'home':case 'remote':case 'add':case 'create':case 'clone':if(a==='clone')sourceURL='';goHome(a);break
 case 'makeBook':makeBook();break
 case 'open':modal('打开仓库',field('name','本地仓库','',library.map(x=>x.path).concat('添加其他工作副本…')),d=>{dismiss();let q=library.find(x=>x.path===d.name);q?switchRepo(q):goHome('add')},'打开');break
 case 'openBook':switchRepo(library[j]);break
 case 'cloneBook':sourceURL=remoteUrl(hosted[j]);goHome('clone');break
 case 'url':copyText(remoteUrl(hosted[j]));break
 case 'folder':modal('新建分组',field('name','分组名称 *'),d=>{if(!d.name||folders.includes(d.name))return trouble('请输入未使用的分组名。','name');folders.push(d.name);paint()},'创建');break
 case 'moreBook':navTarget={j};showMenu('bookMenu',at);break
 case 'sortBook':library.sort((x,y)=>x.tab.localeCompare(y.tab));paint();break
 case 'bookEdit':modal('编辑书签',field('name','书签名称',b.tab)+field('folder','分组',b.folder||'未分组',['未分组',...folders]),d=>{if(!d.name)return trouble('请输入书签名称。','name');b.tab=d.name;b.folder=d.folder;paint()},'保存');break
 case 'bookInfo':notice(b.tab,b.path+' · '+b.branch+' · '+b.history.length+' 次提交');break
 case 'bookRemove':confirmIt('移除书签？','只会从本地列表移除 '+b.tab+'，工作副本将保留。','移除',()=>{library.splice(idx,1);paint()});break
 case 'bookCopy':copyText(b.path);break
 case 'bookFinder':case 'bookTerminal':case 'bookWeb':notice('外部应用预览',a==='bookWeb'?b.url||'尚未配置远程地址':b.path);break
 case 'tab':j===tabs.length?goHome('home'):switchRepo(tabs[j]);break
 case 'prevTab':case 'nextTab':if(tabs.length)switchRepo(tabs[(tabs.indexOf(r)+(a==='prevTab'?-1:1)+tabs.length)%tabs.length]);break
 case 'closeTab':if((v===''&&home)||j===tabs.length){if(tabs.length)switchRepo(r)}else closeTabs([v===''?r:tabs[j]].filter(Boolean));break
 case 'tabOnly':closeTabs(tabs.filter(x=>x!==t));break
 case 'tabCloseRight':closeTabs(tabs.slice(idx+1));break
 case 'tabLeft':case 'tabRight':tabs.splice(idx,1);tabs.splice(idx+(a==='tabLeft'?-1:1),0,t);paint();break
 case 'renameTab':modal('重命名标签页',field('name','名称',t.tab),d=>{if(!d.name)return trouble('请输入名称。','name');t.tab=d.name;paint()},'保存');break
 case 'tabCopy':copyText(t.path);break
 case 'tabFinder':case 'tabTerminal':notice('外部应用预览',t.path);break
 default:return false
 }
 return true
}

