// This file is injected only into the private smoke-test build.
const q = (selector) => document.querySelector(selector);
const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
async function until(test) {
  for (let i = 0; i < 120; i++) {
    if (test()) return;
    await wait(100);
  }
  throw Error("Timeout: " + test + " " + [q(".management")?.open,q(".projectPages [aria-pressed=true]")?.textContent,q(".workspaceSettings")?.hidden,q(".projectScroll")?.innerText.slice(0,75)]);
}
async function detachFromMenu(button) {
  button.dispatchEvent(new MouseEvent("contextmenu", {bubbles:true,cancelable:true}));
  await until(() => q(".tabMenu[open] button:nth-child(2)")?.innerText === "Detach");
  q(".tabMenu button:nth-child(2)").click();
  await until(() => !q(".tabMenu[open]"));
}
function setText(area, value) {
  Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value").set.call(area, value);
  area.dispatchEvent(new Event("input", {bubbles:true}));
}
async function selectProject(index) {
  const row = () => document.querySelectorAll(".projectList button")[index];
  await until(row);
  row().click();
  await until(() => q(".projectHeading small")?.textContent === row()?.title);
}
async function projectPage(label) {
  const button = () => [...document.querySelectorAll(".projectPages button")].find(b => b.firstChild?.textContent === label);
  await until(button);
  button().click();
  await until(() => button()?.getAttribute("aria-pressed") === "true");
  const panel = q(".projectScroll");
  if (panel.scrollWidth > panel.clientWidth + 1) throw Error("Project page overflow: " + label);
}
async function signal(file) {
  q(".dockbar button").click();
  await until(() => q(".shellPane .xterm-rows")?.innerText.trim());
  const id = Number(q(".dockbar select").value);
  await window.__TAURI_INTERNALS__.invoke("input", {
    id,
    data: "touch ./" + file + "\r",
  });
}
async function exerciseIme() {
  const textarea = q(".claudePane:not([hidden]) .xterm-helper-textarea");
  const composition = (type, data) =>
    textarea.dispatchEvent(new CompositionEvent(type, { data, bubbles: true }));
  const input = (data, isComposing = false) =>
    textarea.dispatchEvent(
      new InputEvent("input", {
        data,
        inputType: "insertText",
        isComposing,
        bubbles: true,
        composed: true,
      }),
    );

  for (let i = 0; i < 2; i++) {
    const original = textarea.value;
    composition("compositionstart", "");
    for (const partial of ["我", "我想", "我想要"]) {
      composition("compositionupdate", partial);
      textarea.value = original + partial;
      input(partial, true);
    }
    composition("compositionend", "我想要");
    input("我想要");
    await wait(40);
  }

  const original = textarea.value;
  composition("compositionstart", "");
  composition("compositionupdate", "取消");
  textarea.value = original + "取消";
  input("取消", true);
  textarea.value = original;
  composition("compositionend", "");
  await wait(40);

  input("a");
  const clipboardData = new DataTransfer();
  clipboardData.setData("text/plain", "貼上");
  textarea.dispatchEvent(
    new ClipboardEvent("paste", { clipboardData, bubbles: true, cancelable: true }),
  );
  await wait(100);
}
async function checkClaudeRoomResume(project, path) {
  const { invoke, transformCallback } = window.__TAURI_INTERNALS__;
  const view = await invoke("project_room", {
    project,
    action: "setup",
    args: { main: { provider: "claude", model: "claude-fixture", effort: "" } },
  });
  const key = view.settings.session;
  for (const [id, marker] of [[9901, "Main new"], [9902, "Main resumed"]]) {
    let text = "";
    const channel = transformCallback((event) => {
      if (event.message?.length) text += new TextDecoder().decode(new Uint8Array(event.message));
    });
    await invoke("start", {
      launch: { id, path, key, mode: "new", provider: "claude", roomProject: project, rows: 20, cols: 80 },
      output: "__CHANNEL__:" + channel,
    });
    await until(() => text.includes(marker));
    await invoke("end_session", { key });
    await invoke("stop", { id });
  }
}

async function test() {
  await until(() => q(".today b"));
  if (localStorage.getItem("restarting")) {
    await until(() => q(".today b")?.textContent === "$4.02");
    q(".today").click();
    await until(() => q(".draftCost")?.textContent.includes("$0.02"));
    if (q(".spend strong")?.textContent !== "$4.02") throw Error("Wrong generation project");
    q(".usage button").click();
    await until(
      () =>
        q(".panes.stack") &&
        q('.pin[aria-pressed="true"]') &&
        q("nav .tab:first-child")?.textContent.includes("Codex"),
    );
    await until(
      () =>
        q(".agent")?.innerText.includes("Codex") &&
        q(".sidebar").offsetWidth ===
          Math.min(340, Math.round(window.innerWidth * 0.45)),
    );
    q("[title='Projects and decisions']").click();
    await until(() => q(".management .managed .primary"));
    q(".management .managed .primary").click();
    await until(() =>
      !q(".management[open]") &&
      q('nav button[aria-pressed="true"]')?.textContent.includes("· Main"),
    );
    if (document.querySelectorAll("nav .tab:not(.workerTab)").length !== 3)
      throw Error("Main duplicated");
    await until(() => document.querySelectorAll(".workerTab").length === 1);
    if (!q(".workerTab").textContent.includes("QA")) throw Error("Hidden mission tab came back");
    await until(() => q(".workerTree > li > button"));
    q(".workerTree > li > button").click();
    await until(() => document.querySelectorAll(".workerTab").length === 2);
    q("nav .tab:first-child button").click();
    q("[title='Agent settings']").click();
    await until(
      () => q('[aria-label="Main agent model"]')?.value === "fixture-visible",
    );
    q(".agentSettings button").click();
    q("[title='Projects and decisions']").click();
    await until(() =>
      q(".management .schedule")?.textContent.includes(
        "Scheduled review completed",
      ),
    );
    // Leave the original project's three sessions running. Remove the other
    // folder with one detached Main, one visible CLI and a docked shell.
    const runningKeys = () => window.__TAURI_INTERNALS__.invoke("running");
    const original = (await runningKeys()).sort();
    await selectProject(1);
    q(".projectHeading .primary").click();
    await until(() => q(".claudePane:not([hidden]) .xterm-rows")?.innerText.includes("Main resumed"));
    const reviewFolder = () => q('.project [title$="test project-review"]')?.closest(".project");
    await until(reviewFolder);
    await detachFromMenu(reviewFolder().querySelector(".item"));
    await until(() => !reviewFolder().querySelector(".item"));
    reviewFolder().querySelector('[title="New session in this project"]').click();
    await until(() => q(".claudePane:not([hidden]) .xterm-rows")?.innerText.includes("fixture")
      || q(".claudePane:not([hidden]) .xterm-rows")?.innerText.includes("Mock Claude"));
    q(".dockbar button").click();
    await until(() => q(".dockbar select")?.title.endsWith("test project-review"));
    const remove = () => reviewFolder().querySelector('[title="Remove project from sidebar"]').click();
    remove();
    await until(() => q("dialog[open] .danger"));
    q("dialog[open] button").click();
    if ((await runningKeys()).length !== original.length + 2) throw Error("Cancel stopped a session");
    remove();
    await until(() => q("dialog[open] .danger"));
    q("dialog[open] .danger").click();
    await until(() => !reviewFolder() && !q(".shellPane"));
    await until(() => !JSON.parse(localStorage.getItem("workspace")).some(w => w.path.endsWith("test project-review")));
    if (JSON.stringify((await runningKeys()).sort()) !== JSON.stringify(original))
      throw Error("Removal did not close exactly the selected project's sessions");
    q("nav .tab:first-child button").click();
    await wait(200);
    await signal("restart-ok");
    return;
  }
  await until(() => q(".today b")?.textContent === "$4.00");
  if (q(".sidebar").offsetWidth < 220) throw Error("sidebar too small");
  q(".today").click();
  await until(() => q(".spend strong")?.textContent === "$4.00");
  q(".usage .ranges button:last-child").click();
  await until(() => q(".bars i") || new Date().getDate() === 1);
  q(".usage button").click();
  q('.sidebar [title="Ctrl + Shift + H"]').click();
  await until(() => q("article button"));
  q("article button").click();
  await until(() => q(".attention")?.textContent.includes("Approval"));
  await exerciseIme();
  const files = '.fileDesk[open] ';
  const file = name => q(files+'.fileListPane button[title="'+name+'"]');
  const action = name => [...document.querySelectorAll(files+'button')].find(b=>b.textContent===name);
  q('[title="Workspace files"]').click();
  await until(()=>file("previews"));
  file("previews").click();
  await until(()=>file("sample.ts"));
  file("sample.ts").click();
  await until(()=>q(files+".codeViewer .hljs-number")?.textContent==="42");
  file("icon.png").click();
  await until(()=>q(files+"img")?.naturalWidth);
  file("sample.pdf").click();
  await until(()=>q(files+"canvas")?.width===420);
  file("report.md").click();
  await until(()=>q(files+".markdown h1")?.textContent==="Smoke report");
  await until(()=>q(files+".markdown img")?.naturalWidth);
  action("Live").click();
  await until(()=>q(files+"textarea"));
  setText(q(files+"textarea"),"# Smoke saved");
  await until(()=>q(files+"h1")?.textContent==="Smoke saved");
  action("Close").click();
  await until(()=>action("Keep editing"));
  action("Keep editing").click();
  await wait(50);
  action("Save").click();
  await until(()=>action("Save").disabled&&!action("Reload").disabled);
  action("Close").click();
  await until(()=>!q(".fileDesk[open]"));
  window.dispatchEvent(new KeyboardEvent("keydown",{ctrlKey:true,shiftKey:true,code:"KeyP"}));
  await until(()=>q(".jumpBox[open] .jumpResults button"));
  q(".jumpBox").close();
  q(".deskActions button:last-child").click();
  await until(()=>q(".jumpBox[open] .jumpResults")?.textContent.includes("Permission"));
  q(".jumpBox").close();
  const inputArea=q(".claudePane:not([hidden]) .xterm-helper-textarea");
  inputArea.dispatchEvent(new KeyboardEvent("keydown",{bubbles:true,ctrlKey:true,shiftKey:true,code:"KeyF"}));
  await until(()=>q(".termFind:not([hidden]) input"));
  const find=q(".termFind:not([hidden]) input");
  find.value="this-search-has-no-match";
  find.dispatchEvent(new Event("input"));
  await until(()=>q(".termFind output").value==="Not found");
  q(".termFind button:last-child").click();
  const firstTab=q("nav .tab");
  firstTab.dispatchEvent(new MouseEvent("contextmenu",{bubbles:true,cancelable:true}));
  await until(()=>q(".tabMenu[open] .swatches"));
  q(".swatches button:nth-child(2)").click();
  await until(()=>firstTab.style.borderTop);
  for(const caption of ["Pin session","Unpin session"]){
    firstTab.dispatchEvent(new MouseEvent("contextmenu",{bubbles:true,cancelable:true}));
    await until(()=>q(".tabMenu[open]")?.textContent.includes(caption));
    [...document.querySelectorAll(".tabMenu button")].find(b=>b.textContent===caption).click();
    await wait(40);
  }
  await until(() => q(".gitButton")?.textContent.includes("main"));
  q(".gitButton").click();
  await until(() => q(".fileName"));
  q(".fileName").click();
  await until(() => q(".patch pre")?.textContent.includes("+updated"));
  if (!q(".patch .added")?.dataset.new) throw Error("Missing line numbers");
  q(".patch .fileBar button:nth-child(2)").click();
  await until(()=>q(".patch .splitDiff .added"));
  q(".patch .splitDiff .added").click();
  await until(()=>q(".patch .reviewNote b")?.textContent.includes("test file · new 2"));
  q(".reviewNote button:last-of-type").click();
  q(".patch .fileBar button:first-child").click();
  if (!q(".commitDraft button").disabled) throw Error("Message generation enabled without staged files");
  for (const provider of ["codex", "claude"]) {
    const title = provider === "codex" ? "Add Codex fixture" : "Add Claude fixture";
    q('[aria-label="Stage z-' + provider + '"]').click();
    await until(() => q('[aria-label="Unstage z-' + provider + '"]') && !q(".commitDraft button").disabled);
    choose(q(".commitDraft select"), provider);
    await until(() => localStorage.getItem("gitCommitProvider") === provider);
    q(".commitDraft button").click();
    const field = q(".commitBox textarea");
    await until(() => field.value === title && !field.disabled && document.activeElement === field);
    if (!q('[aria-label="Unstage z-' + provider + '"]') || !q(".commitDraft button").disabled)
      throw Error("Generation changed staging or allowed overwriting the draft");
    const expected = provider === "codex" ? "$4.01" : "$4.02";
    await until(() => q(".today b")?.textContent === expected);
    setText(field, title + " edited");
    await until(() => !q(".commitBox .primary").disabled);
    q(".commitBox .primary").click();
    await until(() => q(".gitPanel [role=status]")?.textContent.includes("Committed"));
    await until(() => !q('[aria-label="Unstage z-' + provider + '"]'));
  }
  q(".fileRow .stageButton").click();
  await until(() => q(".groupHead")?.textContent.includes("Staged"));
  await until(() => !q(".commitBox textarea").disabled);
  const note = q(".commitBox textarea");
  Object.getOwnPropertyDescriptor(
    HTMLTextAreaElement.prototype,
    "value",
  ).set.call(note, "Smoke commit");
  note.dispatchEvent(new Event("input", { bubbles: true }));
  await until(() => !q(".commitBox .primary").disabled);
  q(".commitBox .primary").click();
  await until(() =>
    q(".gitPanel [role=status]")?.textContent.includes("Committed"),
  );
  q(".gitViews button:nth-child(2)").click();
  await until(() => q(".commitRow")?.textContent.includes("Smoke commit"));
  q(".commitRow").click();
  await until(() => q(".patch pre")?.textContent.includes("+updated"));
  q(".gitViews button:last-child").click();
  await until(() => q(".branchMode"));
  q(".gitPanel .branchMode button:last-child").click();
  await until(() => q(".gitPanel input"));
  const name = q(".gitPanel input");
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(
    name,
    "review",
  );
  name.dispatchEvent(new Event("input", { bubbles: true }));
  await until(() => !q(".gitPanel .primary").disabled);
  q(".gitPanel .primary").click();
  await until(() => document.querySelectorAll(".treeLine").length === 2);
  q(".gitPanel .row button:last-child").click();
  await until(() => !q(".gitPanel[open]"));
  window.dispatchEvent(
    new KeyboardEvent("keydown", {
      code: "KeyK",
      ctrlKey: true,
      shiftKey: true,
    }),
  );
  await until(() => q(".overview[open] .card.rank0 .cardRow"));
  await until(() => q(".overview .cardHead small")?.textContent.includes("main"));
  await until(() =>
    q(".overview .cardRow")?.textContent.includes("Test workspace"),
  );
  if (!q(".overview .tally").textContent.includes("1 need you"))
    throw Error("Unexpected overview tally");
  q(".overview .cardRow").click();
  await until(() => !q(".overview[open]"));
  q(".pin").click();
  q("header [title='New session']").click();
  q("[aria-label='Default CLI'] button:last-child").click();
  await wait(100);
  q("dialog[open] button").click();
  q("[title='Agent settings']").click();
  await until(() => q(".agentSettings[open]"));
  const model = q('[aria-label="Main agent model"]');
  const mainProvider = q(".agentSettings fieldset select");
  function choose(el, value) {
    el.value = value;
    el.dispatchEvent(new Event("change", { bubbles: true }));
  }
  await until(() => model.querySelector('[value="fixture-visible"]'));
  if (
    model.querySelector('[value="fixture-hidden"]') ||
    model.value !== "gpt-6.3-astra" ||
    q(".agentSettings form button").disabled
  )
    throw Error("Invalid initial model choices");
  const missionProvider = q(".agentSettings fieldset:nth-of-type(2) select");
  choose(missionProvider, "codex");
  await until(() => q(".missionDefaults")?.textContent.includes("Terra"));
  for (const family of ["Sol", "Luna", "Astra"]) {
    if (!q(".missionDefaults").textContent.includes(family)) throw Error("Missing model " + family);
  }
  choose(missionProvider, "claude");
  await until(() => q(".missionDefaults")?.textContent.includes("Haiku"));
  choose(model, "fixture-visible");
  choose(mainProvider, "claude");
  await until(
    () => model.querySelector('[value="claude-fixture"]') && !model.value,
  );
  choose(model, "claude-fixture");
  choose(mainProvider, "codex");
  await until(
    () => model.querySelector('[value="fixture-visible"]') && model.value === "gpt-6.3-astra",
  );
  choose(model, "fixture-visible");
  const effort = q(".agentSettings fieldset label:last-child select");
  effort.value = "high";
  effort.dispatchEvent(new Event("change", { bubbles: true }));

  q(".agentSettings form label:last-of-type input[type=checkbox]").click();
  q(".agentSettings form button").click();
  await until(() => JSON.parse(localStorage.getItem("agentProfiles"))?.memory);
  q(".agentSettings .ranges button:last-child").click();
  const task = q(".agentSettings textarea");
  Object.getOwnPropertyDescriptor(
    HTMLTextAreaElement.prototype,
    "value",
  ).set.call(task, "Fixture handoff");
  task.dispatchEvent(new Event("input", { bubbles: true }));
  await until(() => !q(".agentSettings .primary").disabled);
  q(".agentSettings .primary").click();
  await until(() =>
    q(".claudePane:not([hidden]) .xterm-rows")?.innerText.includes("Codex"),
  );
  q("[title='Split terminal']").click();
  q("dialog[open] .recent").click();
  await until(
    () => document.querySelectorAll(".side section:not([hidden])").length === 2,
  );
  q("[title='Split terminal']").click();
  q("dialog[open] .ranges button:last-child").click();
  await wait(100);
  q("dialog[open] .recent").click();
  await until(() => q(".panes.stack"));
  const attachedPane = document.querySelectorAll(".panes .claudePane")[1];
  q("nav .tab:last-child .hideTab").click();
  const hidden = () => [...document.querySelectorAll(".project .item")].find(btn => btn.textContent.includes("Hidden"));
  await until(hidden);
  if (!attachedPane?.isConnected || q(".panes.stack")) throw Error("Hide detached a terminal or left it visible in split");
  hidden().click();
  await until(() => q(".panes.stack"));
  await detachFromMenu(q("nav .tab:last-child button"));
  await until(() => q(".tree .row button")?.innerText.includes("Reattach"));
  q(".tree .row button").click();
  await until(
    () => q(".panes.stack") && q(".agent")?.innerText.includes("Codex"),
  );
  const transfer = new DataTransfer();
  const first = q("nav .tab");
  q("nav .tab:last-child").dispatchEvent(
    new DragEvent("dragstart", { dataTransfer: transfer, bubbles: true }),
  );
  first.dispatchEvent(
    new DragEvent("drop", { dataTransfer: transfer, bubbles: true }),
  );
  await until(() => q("nav .tab:first-child").textContent.includes("Codex"));
  q(".grip.left").dispatchEvent(
    new KeyboardEvent("keydown", { code: "ArrowRight", bubbles: true }),
  );
  await until(
    () =>
      q(".sidebar").offsetWidth ===
      Math.min(340, Math.round(window.innerWidth * 0.45)),
  );
  q("[title='Terminal preferences']").click();
  const theme = q("dialog[open] label:last-of-type select");
  theme.value = "Midnight";
  theme.dispatchEvent(new Event("change", { bubbles: true }));
  await until(() => localStorage.getItem("appearance").includes("Midnight"));
  q("dialog[open] button").click();
  const path = JSON.parse(localStorage.getItem("workspace"))[0].path;
  await window.__TAURI_INTERNALS__.invoke("manage_projects", {
    action: "add",
    args: {
      path,
      profile: { provider: "claude", model: "", effort: "low" },
      memory: true,
    },
  });
  const board = await window.__TAURI_INTERNALS__.invoke("manage_projects", {
    action: "add",
    args: {
      path: path + "-review",
      profile: { provider: "claude", model: "", effort: "low" },
    },
  });
  const review = board.projects[1];
  await checkClaudeRoomResume(review.id, review.path);
  q("[title='Projects and decisions']").click();
  await selectProject(1);
  const search = q(".projectRail input");
  const filterProjects = (text) => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(search, text);
    search.dispatchEvent(new Event("input", {bubbles:true}));
  };
  filterProjects("REVIEW");
  await until(() => document.querySelectorAll(".projectList button").length === 1 && q(".projectList button").title === review.path);
  filterProjects("");
  await until(() => document.querySelectorAll(".projectList button").length === 2);
  const reviewRow = () => q(".management .managed");
  await projectPage("Memory");
  await until(() => q(".sharedProgress"));
  await projectPage("Reports");
  await projectPage("Workspace");
  const workspace = () => reviewRow().querySelector(".workspaceSettings");
  await until(() => workspace()?.offsetWidth);
  choose(workspace().querySelector("select"), "folder");
  await until(() => workspace().textContent.includes("Git off"));
  await projectPage("Missions");
  await projectPage("Workspace");
  if (workspace().querySelector("select").value !== "folder") throw Error("Lost workspace draft");
  [...workspace().querySelectorAll("button")].find(b => b.textContent === "Git off").click();
  await until(() => !workspace().querySelector("input").value && !workspace().querySelector(".primary").disabled);
  workspace().querySelector(".primary").click();
  await until(() => workspace().querySelector(".savedWorkspace").textContent.includes("Git off"));
  if (await window.__TAURI_INTERNALS__.invoke("git_status", {path:review.path}))
    throw Error("Disabled Git panel still returned a repository");
  choose(workspace().querySelector("select"), "git");
  [...workspace().querySelectorAll("button")].find(b => b.textContent === "Use main folder").click();
  await until(() => workspace().querySelector("input").value === review.path && !workspace().querySelector(".primary").disabled);
  workspace().querySelector(".primary").click();
  await until(() => workspace().querySelector(".savedWorkspace").textContent.includes("Git worktree"));
  await projectPage("Missions");
  await until(() => !workspace().offsetWidth);
  q(".management .missionIntro button").click();
  await until(() => q(".missionEditor[open]"));
  setText(q(".missionEditor textarea"), "Fixture draft");
  setText(document.querySelectorAll(".missionEditor textarea")[1], "Check the result");
  await until(() => !q(".missionEditor .primary").disabled);
  q(".missionEditor .primary").click();
  await until(() => q(".management .assignment")?.textContent.includes("Fixture draft"));
  q(".management .assignment button").click();
  await until(() => q(".missionEditor[open]"));
  setText(q(".missionEditor textarea"), "Changed fixture draft");
  await until(() => q(".missionEditor textarea").value === "Changed fixture draft");
  q(".missionEditor .primary").click();
  await until(() => q(".management .assignment")?.textContent.includes("Changed fixture draft"));
  q(".management .assignment button:nth-child(2)").click();
  await until(() => !q(".management .assignment"));
  reviewRow().querySelector(".projectHeading .primary").click();
  await until(() => !q(".management[open]") && q('nav .tab button[aria-pressed="true"]')?.textContent.includes("Main"));
  await until(() => q(".claudePane:not([hidden]) .xterm-rows")?.innerText.includes("Main resumed"));
  const oldMain = () => JSON.parse(localStorage.getItem("workspace")).find(w => w.roomProject === review.id);
  await until(oldMain);
  const key = oldMain().session;
  q("[title='Projects and decisions']").click();
  await projectPage("Settings");
  [...reviewRow().querySelectorAll("button")].find(b => b.innerText === "Remove").click();
  await until(() => reviewRow()?.querySelector(".danger"));
  reviewRow().querySelector(".danger").click();
  await until(() => document.querySelectorAll(".projectList button").length === 1 && !oldMain());
  const { invoke } = window.__TAURI_INTERNALS__;
  if ((await invoke("running")).includes(key)) throw Error("Forgotten Main still running");
  const replaced = await invoke("manage_projects", {
    action: "add", args: { path: review.path, profile: review.profile },
  });
  await checkClaudeRoomResume(replaced.projects[1].id, review.path);
  q(".management button").click();
  q("[title='Projects and decisions']").click();
  await until(() => q(".management[open] .managed .primary"));
  q(".management .managed .primary").click();
  await until(() =>
      !q(".management[open]") &&
      q('nav button[aria-pressed="true"]')?.textContent.includes("· Main"),
    );
  q("[title='Projects and decisions']").click();
  await projectPage("Missions");
  for(const task of ["Build the room fixture","Verify the room fixture"]){
    const approval = () => [...document.querySelectorAll(".management[open] .assignment")].find(a=>a.textContent.includes(task)&&a.querySelector(".primary"));
    await until(approval);
    if(task.startsWith("Build")&&!approval().textContent.includes("Unverified request")) throw Error("Missing manual verification warning");
    approval().querySelector(".primary").click();
    await until(()=>!approval());
  }
  q(".management button").click();
  await until(() => document.querySelectorAll(".workerTab button:first-child").length === 2);
  await until(() => q(".missionLatest")?.textContent.includes("Read · isolated.txt"));
  await until(() => [...document.querySelectorAll(".workerTab small")].every((item) => item.textContent === "completed"));
  const coding = q(".project .workerTree > li > button");
  const qa = q(".project .workerTree .workerTree > li > button");
  if (!coding?.textContent.includes("coding") || !qa?.textContent.includes("qa")
    || !qa.textContent.includes("Verify the room fixture")
    || qa.getBoundingClientRect().left <= coding.getBoundingClientRect().left)
    throw Error("Worker hierarchy missing");
  qa.click();
  await until(() => q(".workerPane")?.textContent.includes("Main reviewed the QA evidence"));
  if (!q(".workerPane").textContent.includes("QA verified coding snapshot")) throw Error("QA did not receive coding evidence");
  await until(() => q(".missionFile")?.textContent.includes("isolated.txt"));
  if (!coding.textContent.includes("Sonnet") || !qa.textContent.includes("Opus"))
    throw Error("Wrong Claude mission models");
  if (!q(".missionSteps")?.textContent.includes("Read · isolated.txt")) throw Error("Missing mission activity");
  if (document.querySelectorAll(".missionTimeline li").length < 4) throw Error("Missing mission history");
  q(".missionFile").click();
  await until(() => q(".missionFiles pre")?.textContent.includes("isolated implementation"));
  q(".missionFile").click();
  q(".workerTab button[aria-pressed=true]").nextElementSibling.click();
  await until(() => !q(".workerPane") && document.querySelectorAll(".workerTab").length === 1);
  q(".missionFold").click();
  await until(() => !q(".workerTree"));
  q(".missionFold").click();
  await until(() => q(".workerTree .workerTree button"));
  q(".workerTree .workerTree button").click();
  await until(() => q(".workerActions .primary"));
  await until(() => q(".missionFile"));
  [...document.querySelectorAll(".workerTab")].find(t => t.textContent.includes("coding")).querySelector(".hideMission").click();
  await until(() => document.querySelectorAll(".workerTab").length === 1);
  if (!q(".workerActions .primary")) throw Error("Closing another tab changed the active mission");
  await detachFromMenu(q(".workerTree .workerTree .workerItem"));
  await until(() => !q(".workerTab") && !q(".workerTree .workerTree"));
  q(".sidebar button.workspace").click();
  await until(() => q(".detachedMission button"));
  q(".detachedMission button").click();
  await until(() => q(".workerTree .workerTree .workerItem"));
  await detachFromMenu(q(".workerTab button"));
  await until(() => !q(".workerTab") && !q(".workerTree .workerTree"));
  q("[title='Projects and decisions']").click();
  await projectPage("Missions");
  const qaRun = () => [...document.querySelectorAll(".missionEntry button:first-child")].find(b => b.textContent.includes("Verify the room fixture"));
  await until(qaRun);
  qaRun().click();
  await until(() => q(".workerActions .primary") && q(".workerTree .workerTree"));
  q(".workerPane .missionIntro button").click();
  await until(() => q(".missionEditor[open] textarea")?.value.includes("Verify the room fixture"));
  q(".missionEditor button[type=button]").click();
  await until(() => !q(".missionEditor"));
  q(".workerActions [title='Workspace files']").click();
  await until(()=>file("isolated.txt"));
  if(file("previews")) throw Error("Mission showed project root");
  action("Close").click();
  await wait(60);
  q(".missionFile").click();
  await until(()=>q(".missionFiles .added"));
  q(".missionFiles .added").click();
  await until(()=>q(".reviewNote textarea"));
  setText(q(".reviewNote textarea"),"Check this line");
  await until(()=>q(".reviewNote .primary")&&!q(".reviewNote .primary").disabled);
  q(".reviewNote .primary").click();
  await until(()=>q(".feedbackDraft textarea")?.value.includes("isolated.txt · new 1"));
  q(".feedbackDraft button:last-child").click();
  const chatOutput = () => q(".claudePane:not([hidden]) .xterm-rows")?.innerText;
  await until(() => chatOutput()?.includes("QA chat ready"));
  const chat = JSON.parse(localStorage.getItem("workspace")).find(w => w.workerProject === 1);
  if (!chat || !q(".workerChat")) throw Error("Missing worker chat tab");
  await until(()=>q(".workerChat .toolStep")?.textContent==="Read");
  const chatInput = q(".claudePane:not([hidden]) .xterm-helper-textarea");
  chatInput.dispatchEvent(new InputEvent("input", {data:"what passed", inputType:"insertText", bubbles:true}));
  chatInput.dispatchEvent(new KeyboardEvent("keydown", {key:"Enter", code:"Enter", keyCode:13, bubbles:true}));
  await until(() => chatOutput()?.includes("Reply to what passed"));
  await detachFromMenu(q(".workerChat"));
  q(".sidebar button.workspace").click();
  const reconnect=()=>[...document.querySelectorAll("dialog[open] .sessionRow")].find(r=>r.textContent.includes(chat.session.slice(0,8)))?.querySelector("button");
  await until(()=>reconnect()?.textContent==="Reattach");
  reconnect().click();
  await until(()=>chatOutput()?.includes("QA chat ready"));
  q('[title="Workspace files"]').click();
  await until(()=>file("isolated.txt"));
  if(file("previews"))throw Error("Reattached chat escaped its worktree");
  action("Close").click();
  await wait(80);
  await invoke("end_session", {key: chat.session});
  await until(() => q(".workerChat .Ended"));
  q('nav .tab button[aria-pressed="true"]').closest(".tab").querySelector(".hideTab").click();
  await until(() => q(".workerChat")?.textContent.includes("Hidden"));
  q("[title='Projects and decisions']").click();
  await until(() => q(".management[open] .managed"));
  await projectPage("Automation");
  const stats = [...document.querySelectorAll(".management summary")].find(s=>s.textContent==="Mission reliability");
  stats.click();
  await until(()=>stats.parentElement.textContent.includes("Completed 1 (100%)"));
  stats.click();
  const editor = q(".management .managed .schedule");
  editor.querySelector("summary").click();
  const goal = editor.querySelector("textarea");
  Object.getOwnPropertyDescriptor(
    HTMLTextAreaElement.prototype,
    "value",
  ).set.call(goal, "Check for test completion");
  goal.dispatchEvent(new Event("input", { bubbles: true }));
  await until(() => !editor.querySelector(".primary").disabled);
  editor.querySelector(".primary").click();
  await until(() => editor.textContent.includes("Scheduled review completed"));
  if (!editor.textContent.includes("0 checks left"))
    throw Error("Unexpected check budget");
  await until(() => q(".projectList button[aria-pressed=true] em[title='New scheduled activity']"));
  await projectPage("Reports");
  await until(() => !q(".projectList em[title='New scheduled activity']"));
  if (!q(".projectScroll").innerText.includes("Scheduled review completed"))
    throw Error("Scheduled result missing from Reports");
  q(".management button").click();
  q("nav .tab:first-child button").click();
  await wait(200);
  localStorage.setItem("restarting", "true");
  await signal("smoke-ok");
}
// Report the failure to the test runner through a temporary shell.
async function fail(e) {
  const { invoke, transformCallback } = window.__TAURI_INTERNALS__;
  const alert = [q(".fileDesk[open] [role=alert]"),q("dialog[open] [role=alert]"), q('nav .tab button[aria-pressed="true"]'),q(".claudePane:not([hidden]) footer"),q(".claudePane:not([hidden]) .xterm-rows")].map(el => el?.innerText?.trim()?.slice(0,120)).join(" ");
  document.body.textContent = String(e);
  await invoke("start", {
    launch: { id: 9999, key: "", mode: "shell", path: "/", rows: 20, cols: 80 },
    output: "__CHANNEL__:" + transformCallback(() => {}),
  });
  const text = (e + " " + alert).replace(/[^\w .:()=>[\]"-]/g, " ");
  const data = "echo '" + text + "' > \"$TMUX_TMPDIR/failure\"\r";
  await invoke("input", { id: 9999, data });
}
test().catch(fail);
