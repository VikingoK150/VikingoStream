"use strict";
const $=id=>document.getElementById(id);
let model=null;
let formError="",vpsError="";
function showError(kind,text){if(kind==="vps_error")vpsError=text||"";else formError=text||"";banner("error",formError||vpsError);}
const send=(action,payload={})=>window.ipc.postMessage(JSON.stringify({action,...payload}));
function banner(id,text){const node=$(id);node.textContent=text||"";node.hidden=!text;}
function el(tag,text,cls){const node=document.createElement(tag);if(text!==undefined)node.textContent=text;if(cls)node.className=cls;return node;}
function field(parent,label,key,value,type="text",options){
 const wrap=el("label",undefined,"field");wrap.append(el("span",label));let input;
 if(type==="select"){input=el("select");for(const opt of options){const option=el("option",opt.label);option.value=opt.value;input.append(option);}input.value=String(value);}
 else{input=el("input");input.type=type;input.value=value??"";if(type==="number"){input.min=key==="lan_port"?"1":"1";input.max=key==="lan_port"?"65535":"255";}if(key==="vps")input.placeholder="217.216.66.240:38810";}
 input.dataset.key=key;
 if(type==="password"){const box=el("div",undefined,"secret");const eye=el("button","Mostrar","secondary");eye.type="button";eye.onclick=()=>{const visible=input.type==="text";input.type=visible?"password":"text";eye.textContent=visible?"Mostrar":"Ocultar";};box.append(input,eye);wrap.append(box);}
 else wrap.append(input);
 parent.append(wrap);return input;
}
function toggle(parent,label,key,value){const wrap=el("label",undefined,"toggle"),input=el("input");input.type="checkbox";input.checked=!!value;input.dataset.key=key;wrap.append(el("span",label),input);parent.append(wrap);}
function options(list){return list.map((label,index)=>({label,value:String(index)}));}
function buildFields(role,profile){const parent=$(role+"Fields");parent.replaceChildren();const host=role==="host";
 if(!host){field(parent,"Nombre de la PC","name",profile.name);field(parent,"IP LAN","lan_ip",profile.lan_ip);}
 else field(parent,"Nombre para compartir","name",profile.name);
 field(parent,"Puerto LAN","lan_port",profile.lan_port,"number");field(parent,"Servidor VPS (opcional)","vps",profile.vps);
 field(parent,"ID del Host","host_id",profile.host_id);field(parent,"Secreto VPS","vps_secret",profile.vps_secret,"password");field(parent,"Token E2E / LAN","token",profile.token,"password");
 if(host){const key=el("button","Generar clave segura");key.onclick=()=>hostCommand("generate_key");parent.append(key);field(parent,"Monitor","monitor",model.monitor,"select",options(model.monitors));field(parent,"Encoder","encoder",model.encoder,"select",["auto","native","ffmpeg"].map(value=>({value,label:value})));field(parent,"Salida de micrófono","mic_output",model.mic_output||"Desactivado","select",model.microphones.map(value=>({value,label:value})));}
 else{field(parent,"FPS","fps",profile.fps,"number");field(parent,"Bitrate Mbps","bitrate",profile.bitrate,"number");toggle(parent,"Bitrate adaptativo","adaptive",profile.adaptive);field(parent,"Bitrate mínimo Mbps","min_bitrate",profile.min_bitrate,"number");toggle(parent,"VSync","vsync",profile.vsync);toggle(parent,"Modo Inmersión","immersion",profile.immersion);toggle(parent,"Micrófono remoto","mic",profile.mic);field(parent,"Micrófono","mic_device",profile.mic_device||"Predeterminado","select",model.microphones.map(value=>({value,label:value})));}
 for(const [key,label] of [["audio","Audio"],["input","Teclado / Mouse"],["gamepad",host?"Mando Xbox 360":"Mando Bluetooth / USB"],["clipboard","Portapapeles"]])toggle(parent,label,key,profile[key]);
}
function collect(){let base=model.role==="host"?{...model.profile}:{...model.profiles[model.selected]};const parent=$(model.role+"Fields");for(const input of parent.querySelectorAll("[data-key]")){const key=input.dataset.key;if(["monitor","encoder","mic_output"].includes(key))continue;base[key]=input.type==="checkbox"?input.checked:input.type==="number"?Number(input.value):input.value;}return base;}
function hostCommand(action){const data={profile:collect(),monitor:Number($("hostFields").querySelector('[data-key="monitor"]').value),encoder:$("hostFields").querySelector('[data-key="encoder"]').value,mic_output:$("hostFields").querySelector('[data-key="mic_output"]').value};send(action,data);}
function badge(text,tone){return el("span",text,"badge "+(tone||"idle"));}
function status(data){if(!model)return;Object.assign(model,data);
 const running=!!model.running;
 $("home").disabled=running;
 $("switchHost").disabled=running&&model.role!=="host";
 $("switchClient").disabled=running&&model.role!=="client";
 $("switchHost").setAttribute("aria-pressed",String(model.role==="host"));
 $("switchClient").setAttribute("aria-pressed",String(model.role==="client"));
const badges=$("badges");badges.replaceChildren(badge(model.status||"LISTO",model.tone));if(model.role==="host"){const v=badge(model.vigem?"ViGEmBus · Listo":"Instalar ViGEmBus",model.vigem?"online":"idle");if(!model.vigem){v.style.cursor="pointer";v.setAttribute("role","button");v.tabIndex=0;v.onclick=()=>send("install");v.onkeydown=e=>{if(e.key==="Enter"||e.key===" ")send("install");};}badges.append(v);$("startHost").textContent=model.running?"Detener Host":"Iniciar Host";$("startHost").classList.toggle("danger",!!model.running);for(const node of $("hostFields").querySelectorAll("input,select,button"))node.disabled=!!model.running;$("saveHost").disabled=!!model.running;}else{$("connect").disabled=!!model.running||!model.profiles.length;}
 if(data.logs!==undefined){$("logs").textContent=data.logs||"Listo.";if($("logs").parentElement.open)$("logs").scrollTop=$("logs").scrollHeight;}
}
function render(data){model=data;const welcome=data.role==="welcome";
 $("roleLabel").textContent=data.role==="host"?"Host":data.role==="client"?"Cliente":"";
 $("welcomeView").hidden=!welcome; $("accountCard").hidden=welcome; $("roleSwitch").hidden=welcome; $("badges").hidden=welcome;
$("hostView").hidden=data.role!=="host";$("clientView").hidden=data.role!=="client";
 if(data.role==="host"){$("hostName").textContent=data.profile.host_id||data.profile.name;$("lanAddress").textContent=data.ips[0]||"No hay IP LAN detectada"; const secondary=$("secondaryIps"); secondary.textContent=data.ips.length>1?"Otras interfaces: "+data.ips.slice(1).join(" · "):"";secondary.hidden=data.ips.length<=1;buildFields("host",data.profile);}
 else if(data.role==="client"){const list=$("profileList");list.replaceChildren();data.profiles.forEach((profile,index)=>{const button=el("button",undefined,"profile"+(index===data.selected?" selected":""));button.append(el("span","▣","pc"),el("strong",profile.name),el("small",profile.vps?profile.host_id+" · VPS "+profile.vps:"LAN · "+profile.lan_ip+":"+profile.lan_port),el("small","1080p"+profile.fps+" · "+profile.bitrate+" Mbps"));button.onclick=()=>send("select",{index});list.append(button);});
  const p=data.profiles[data.selected];$("selectedName").textContent=p?.name||"Sin perfiles";$("deletePc").disabled=!p;$("saveClient").disabled=!p;if(p)buildFields("client",p);else $("clientFields").replaceChildren();
 }
 status(data);renderCloud(data.cloud);
}
function modal(title,build){$("modalTitle").textContent=title;$("modalBody").replaceChildren();build($("modalBody"));if(!$("modal").open)$("modal").showModal();}
for(const [id,role] of [["home","welcome"],["welcomeHost","host"],["welcomeClient","client"],["switchHost","host"],["switchClient","client"]]){
 $(id).onclick=()=>{if(model?.role===role)return;showError("error","");send("set_role",{role});};
}
$("closeModal").onclick=()=>$("modal").close();
$("pasteLink").onclick=()=>modal("Importar enlace",body=>{body.append(el("p","Pega el enlace privado vikingo:// recibido del host."));const input=el("textarea");input.placeholder="vikingo://v1/…";const button=el("button","Importar","primary");button.onclick=()=>{send("import_link",{link:input.value});$("modal").close();};body.append(input,button);input.focus();});
$("shortcuts").onclick=()=>modal("Atajos durante la sesión",body=>{for(const line of ["F11 / Alt+Enter — Pantalla completa","Shift+F1 — Ayuda rápida","Shift+F2 — Mouse de juego / escritorio","Shift+F3 — Modo Inmersión","Shift+F4 — HUD de rendimiento","Shift+F12 — Desconectar sesión"])body.append(el("p",line));});
$("newPc").onclick=()=>send("new");$("importFile").onclick=()=>send("import_file");$("deletePc").onclick=()=>modal("Eliminar perfil",body=>{body.append(el("p","¿Eliminar "+model.profiles[model.selected].name+" de tus PCs guardadas?"));const b=el("button","Eliminar","danger-ghost");b.onclick=()=>{send("delete",{index:model.selected});$("modal").close();};body.append(b);});
$("saveClient").onclick=()=>send("save",{profile:collect()});$("connect").onclick=()=>{showError("error","");send("connect",{profile:collect()});};
$("startHost").onclick=()=>model.running?send("stop"):hostCommand("start");$("saveHost").onclick=()=>hostCommand("save");$("copyIp").onclick=()=>send("copy_ip");$("export").onclick=()=>hostCommand("export");$("copyLink").onclick=()=>hostCommand("copy_link");$("qr").onclick=()=>hostCommand("qr");
window.receive=message=>{switch(message.kind){case "state":render(message.data);break;case "cloud":renderCloud(message.data);break;case "status":status(message.data);break;case "error":case "vps_error":showError(message.kind,message.text);break;case "notice":banner("notice",message.text);window.setTimeout(()=>banner("notice",""),2800);break;case "new":render(message.data);$("advanced").open=true;break;case "qr":modal("Compartir por QR",body=>{body.append(el("p","Escanea el QR e importa el enlace. Contiene las credenciales de sesión; compártelo en privado."));const ns="http://www.w3.org/2000/svg",svg=document.createElementNS(ns,"svg"),width=message.rows.length;svg.setAttribute("viewBox","0 0 "+(width+8)+" "+(width+8));svg.setAttribute("shape-rendering","crispEdges");svg.setAttribute("role","img");svg.setAttribute("aria-label","QR del perfil VikingoStream");const bg=document.createElementNS(ns,"rect");bg.setAttribute("width","100%");bg.setAttribute("height","100%");bg.setAttribute("fill","white");svg.append(bg);const path=document.createElementNS(ns,"path");let d="";message.rows.forEach((row,y)=>[...row].forEach((cell,x)=>{if(cell==="1")d+="M"+(x+4)+" "+(y+4)+"h1v1h-1z";}));path.setAttribute("d",d);path.setAttribute("fill","black");svg.append(path);body.append(svg);const b=el("button","Copiar vikingo://");b.onclick=()=>send("copy_generated_link");body.append(b);});break;}};

let cloudModel=null,joinActive=false,approvalHandled="";
const cloudSend=(action,data={},extra={})=>send(action,{cloud:data,...extra});
function cloudButton(text,action,cls){const b=el("button",text,cls);b.onclick=action;return b;}
function cloudModal(register){modal(register?"Crear cuenta VikingoCloud":"Iniciar sesión VikingoCloud",body=>{
 const fields=el("div",undefined,"fields cloud-modal-fields");
 const email=field(fields,"Correo electrónico","email","","email");
 const password=field(fields,"Contraseña","password","","password");password.autocomplete=register?"new-password":"current-password";
 const name=register?field(fields,"Nombre","display_name",""):null;
 const button=cloudButton(register?"Crear cuenta":"Iniciar sesión",()=>{
  if(!email.value||!password.value||(register&&(!name.value||password.value.length<8))){banner("cloudError","Introduce correo, contraseña y nombre válidos.");return;}
  cloudSend(register?"cloud_register":"cloud_login",{email:email.value,password:password.value,display_name:name?.value||""});$("modal").close();
 },"primary");
 body.append(fields,button);email.focus();
});}
$("cloudLogin").onclick=()=>cloudModal(false);$("cloudRegister").onclick=()=>cloudModal(true);$("cloudLogout").onclick=()=>cloudSend("cloud_logout");
$("cloudServerSave").onclick=()=>cloudSend("cloud_url",{url:$("cloudServer").value});
$("cloudRefresh").onclick=()=>cloudSend("cloud_refresh");
$("joinCode").onclick=()=>{joinActive=true;modal("Unirse con código",body=>{
 const fields=el("div",undefined,"fields");const code=field(fields,"Código de acceso","code","");code.placeholder="A542";code.maxLength=6;
 const name=field(fields,"Tu nombre","requester_name",cloudModel?.user?.display_name||"");toggle(fields,"Guardar perfil después de aprobar","save",true);
 const status=el("p","");status.id="joinStatus";status.className="muted";
 const join=cloudButton("Solicitar conexión",()=>{cloudSend("cloud_join",{code:code.value.trim().toUpperCase(),requester_name:name.value.trim(),save:fields.querySelector('[data-key="save"]').checked});join.disabled=true;status.textContent="Solicitando conexión…";},"primary");join.id="joinSubmit";
 const cancel=cloudButton("Cancelar",()=>{cloudSend("cloud_cancel");joinActive=false;$("modal").close();},"secondary");
 body.append(fields,status,el("div",undefined,"share"));body.lastChild.append(join,cancel);code.focus();
});};
for(const [id,role] of [["home","welcome"],["welcomeHost","host"],["welcomeClient","client"],["switchHost","host"],["switchClient","client"]]){
 $(id).onclick=()=>{if(model?.role===role)return;showError("error","");send("set_role",{role});};
}
$("closeModal").onclick=()=>{if(joinActive){cloudSend("cloud_cancel");joinActive=false;}$("modal").close();};
$("modal").addEventListener("cancel",()=>{if(joinActive){cloudSend("cloud_cancel");joinActive=false;}});
function renderCloud(data){if(!data||!model)return;cloudModel=data;
 const signed=!!data.user; const hasSession=!!data.has_session;
 $("cloudUser").textContent=signed?data.user.email:hasSession?"Sesión guardada · sin verificar":"Sin sesión · opcional";
 $("cloudLogin").hidden=hasSession;$("cloudRegister").hidden=hasSession;$("cloudLogout").hidden=!hasSession;
 $("cloudUser").classList.toggle("cloud-online",signed);
 if(document.activeElement!==$("cloudServer"))$("cloudServer").value=data.url;
 banner("cloudError",data.error||"");
 $("cloudCodes").hidden=!(model.role==="host"&&signed);
 $("cloudHosts").hidden=!(model.role==="client"&&signed);
 if(model.role==="host"&&signed){
  const box=$("codeList");box.replaceChildren();const codes=data.codes||[];
  const temp=codes.filter(c=>c.kind==="temp");const permanent=codes.find(c=>c.kind==="permanent");
  for(const [title,kind,items]of [["Código temporal (15 min)","temp",temp],["Código permanente","permanent",permanent?[permanent]:[]]]){
   const row=el("div",undefined,"code-row");const info=el("div");info.append(el("strong",title),el("small",kind==="temp"?"Un uso, con aprobación":"Válido hasta revocarlo"));row.append(info);
   for(const code of items){const item=el("div",undefined,"code-actions");item.append(el("span",code.code,"code-value"),cloudButton("Copiar",()=>cloudSend("cloud_copy",{code:code.code})),cloudButton("Revocar",()=>cloudSend("cloud_revoke",{code:code.code}),"danger-ghost"));if(kind==="permanent")item.append(cloudButton("Regenerar",()=>cloudSend("cloud_code",{kind,regenerate:true})));row.append(item);}
   if(!items.length||kind==="temp")row.append(cloudButton(kind==="temp"?"Generar temporal":"Crear permanente",()=>cloudSend("cloud_code",{kind}),"secondary"));box.append(row);
  }
 }
 if(model.role==="client"&&signed){
  const box=$("cloudHostList");box.replaceChildren();const hosts=data.hosts||[];
  if(!hosts.length)box.append(el("p","Todavía no hay hosts sincronizados.","muted"));
  hosts.forEach((host,index)=>{
   const card=el("div",undefined,"profile cloud-profile");
   card.append(el("span","NUBE · "+(host.online?"EN LÍNEA":"DESCONECTADO"),"badge "+(host.online?"online":"idle")),el("strong",host.display_name),el("small",host.host_id+" · 1080p"+(host.fps||60)+" · "+(host.bitrate||35)+" Mbps"));
   const actions=el("div",undefined,"cloud-profile-actions");
   actions.append(cloudButton("Conectar →",()=>cloudSend("cloud_connect",{},{index}),"primary"),cloudButton("Eliminar",()=>modal("Eliminar PC",body=>{
    body.append(el("p","¿Eliminar "+host.display_name+" ("+host.host_id+") de tu cuenta?"));
    body.append(cloudButton("Eliminar",()=>{cloudSend("cloud_delete_host",{host_id:host.host_id});$("modal").close();},"danger-ghost"));
   }),"danger-ghost"));
   card.append(actions);box.append(card);
  });
 }
 if(joinActive){const s=$("joinStatus"),b=$("joinSubmit");if(s&&b){if(data.join_status==="pending")s.textContent="Esperando aprobación en el Host "+(data.join_host||"")+"…";
 else if(data.join_status==="approved"){joinActive=false;$("modal").close();}
 else if(["denied","expired","error"].includes(data.join_status)){s.textContent=data.join_status==="denied"?"El Host rechazó la solicitud.":data.join_status==="expired"?"La solicitud expiró.":data.error||"Falló la solicitud.";b.disabled=false;}
 }}
 if(model.role==="host"){
  const reqs=data.requests||[];if(!reqs.some(r=>r.id===approvalHandled))approvalHandled="";
  const request=reqs.find(r=>r.id!==approvalHandled);const dialog=$("approval");
  if(!request){if(dialog.open)dialog.close();return;}
  $("approvalText").textContent=request.requester_name+" quiere conectarse usando el código "+request.code;
  $("approvalTime").textContent="Expira en "+request.expires_in_secs+" s";
  $("approve").onclick=()=>{approvalHandled=request.id;cloudSend("cloud_decision",{id:request.id,approved:true});dialog.close();};
  $("deny").onclick=()=>{approvalHandled=request.id;cloudSend("cloud_decision",{id:request.id,approved:false});dialog.close();};
  if(!dialog.open)dialog.showModal();
 }
}

send("ready");