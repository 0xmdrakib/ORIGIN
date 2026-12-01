"use strict";

const header = document.querySelector(".site-header");
const navigation = header.querySelector(".site-nav");
const menu = document.querySelector(".menu-toggle");
const sectionLinks = [...navigation.querySelectorAll('a[href^="#"]')].map((link) => ({
  link,
  section: document.getElementById(link.hash.slice(1)),
}));
document.documentElement.classList.add("js");
menu.hidden = false;

function setMenu(open, restoreFocus = false) {
  navigation.toggleAttribute("data-open", open);
  menu.setAttribute("aria-expanded", String(open));
  menu.setAttribute("aria-label", open ? "Close menu" : "Open menu");
  if (restoreFocus) menu.focus({ preventScroll: true });
}

menu.addEventListener("click", () => setMenu(menu.getAttribute("aria-expanded") !== "true"));
navigation.addEventListener("click", (event) => {
  const link = event.target.closest("a");
  if (!link || !navigation.hasAttribute("data-open")) return;
  setMenu(false);
  if (link.hash) document.getElementById(link.hash.slice(1))?.focus({ preventScroll: true });
});
document.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && navigation.hasAttribute("data-open")) setMenu(false, true);
});
document.addEventListener("click", (event) => {
  if (navigation.hasAttribute("data-open") && !navigation.contains(event.target) && !menu.contains(event.target)) {
    setMenu(false);
  }
});
let compactMenu = menu.getClientRects().length > 0;
new ResizeObserver(() => {
  const compact = menu.getClientRects().length > 0;
  if (compact === compactMenu) return;
  compactMenu = compact;
  const focusInNav = navigation.contains(document.activeElement);
  const focusOnToggle = document.activeElement === menu;
  setMenu(false, compact && focusInNav);
  if (!compact && focusOnToggle) (activeLink || sectionLinks[0].link).focus({ preventScroll: true });
}).observe(menu);
header.addEventListener("focusout", (event) => {
  if (event.relatedTarget && !header.contains(event.relatedTarget)) setMenu(false);
});

let activeLink;
let pendingScrollFrame = 0;

function syncHeader() {
  pendingScrollFrame = 0;
  header.toggleAttribute("data-docked", window.scrollY > 0);
  const readingLine = header.offsetHeight + 24;
  const next = sectionLinks.findLast(({ section }) => section.getBoundingClientRect().top <= readingLine)?.link;
  if (next === activeLink) return;
  activeLink?.removeAttribute("aria-current");
  next?.setAttribute("aria-current", "location");
  activeLink = next;
}

function scheduleHeaderSync() {
  if (!pendingScrollFrame) pendingScrollFrame = requestAnimationFrame(syncHeader);
}

window.addEventListener("scroll", scheduleHeaderSync, { passive: true });
window.addEventListener("resize", scheduleHeaderSync);
window.addEventListener("pageshow", scheduleHeaderSync);
syncHeader();

const examples = document.querySelector("[data-examples]");
const tablist = examples.querySelector("[data-tabs]");
const tabs = [...tablist.querySelectorAll("button")];
const dial = document.querySelector("[data-dial]");
const dialButton = dial.querySelector("button");
const dialPosition = document.querySelector(".dial-position");
let activeIndex = 0;

function activateTab(active, { focus = false, announce = false } = {}) {
  activeIndex = tabs.indexOf(active);
  dial.dataset.position = String(activeIndex);
  if (announce) dialPosition.textContent = active.textContent;
  for (const tab of tabs) {
    const selected = tab === active;
    const panel = document.getElementById(tab.dataset.panel);
    tab.setAttribute("aria-selected", String(selected));
    tab.tabIndex = selected ? 0 : -1;
    panel.toggleAttribute("inert", !selected);
  }
  if (focus) active.focus({ preventScroll: true });
}

tablist.setAttribute("role", "tablist");
for (const tab of tabs) {
  tab.hidden = false;
  tab.setAttribute("role", "tab");
  tab.setAttribute("aria-controls", tab.dataset.panel);
  const panel = document.getElementById(tab.dataset.panel);
  panel.setAttribute("role", "tabpanel");
  panel.setAttribute("aria-labelledby", tab.id);
  panel.tabIndex = 0;
  tab.addEventListener("click", () => activateTab(tab));
}
function syncTabOrientation() {
  const vertical = tabs[0].offsetTop !== tabs[1].offsetTop;
  tablist.setAttribute("aria-orientation", vertical ? "vertical" : "horizontal");
}
syncTabOrientation();
new ResizeObserver(syncTabOrientation).observe(tablist);
tablist.addEventListener("keydown", (event) => {
  const index = tabs.indexOf(event.target);
  if (index < 0) return;
  const vertical = tablist.getAttribute("aria-orientation") === "vertical";
  const targets = {
    [vertical ? "ArrowDown" : "ArrowRight"]: (index + 1) % tabs.length,
    [vertical ? "ArrowUp" : "ArrowLeft"]: (index + tabs.length - 1) % tabs.length,
    Home: 0,
    End: tabs.length - 1,
  };
  if (!Object.hasOwn(targets, event.key)) return;
  event.preventDefault();
  activateTab(tabs[targets[event.key]], { focus: true });
});
activateTab(tabs[0]);
dialButton.hidden = false;
dialButton.addEventListener("click", () => activateTab(tabs[(activeIndex + 1) % tabs.length], { announce: true }));

const toast = document.querySelector(".toast");
const copyTimers = new WeakMap();
let toastTimer;

function announce(message) {
  clearTimeout(toastTimer);
  toast.textContent = message;
  toastTimer = setTimeout(() => { toast.textContent = ""; }, 2600);
}

async function copyText(text) {
  if (navigator.clipboard?.writeText) {
    try {
      await navigator.clipboard.writeText(text);
      return true;
    } catch {
      // Local files and restricted browsers can require a selection-based copy.
    }
  }
  const originalFocus = document.activeElement;
  const field = document.createElement("textarea");
  field.value = text;
  field.readOnly = true;
  field.style.cssText = "position:fixed;inset:0 auto auto 0;width:1px;height:1px;opacity:0";
  document.body.appendChild(field);
  field.select();
  try {
    return document.execCommand("copy");
  } catch {
    return false;
  } finally {
    field.remove();
    originalFocus?.focus({ preventScroll: true });
  }
}

for (const button of document.querySelectorAll("[data-copy]")) {
  button.hidden = false;
  button.addEventListener("click", async () => {
    const source = document.getElementById(button.dataset.copy);
    const label = button.querySelector("span");
    clearTimeout(copyTimers.get(button));
    button.removeAttribute("data-copied");
    if (label) label.textContent = "Copy";
    if (await copyText(source.textContent)) {
      button.setAttribute("data-copied", "");
      if (label) label.textContent = "Copied";
      copyTimers.set(button, setTimeout(() => {
        button.removeAttribute("data-copied");
        if (label) label.textContent = "Copy";
      }, 1800));
      announce("Copied to clipboard.");
    } else {
      const range = document.createRange();
      range.selectNodeContents(source);
      const selection = window.getSelection();
      selection.removeAllRanges();
      selection.addRange(range);
      announce("Text selected. Use your browser’s copy command.");
    }
  });
}

const renameGuide = document.getElementById("rename-commands");
function revealRenameGuide() {
  if (location.hash === "#rename-commands") renameGuide.open = true;
}
for (const link of document.querySelectorAll('a[href="#rename-commands"]')) {
  link.addEventListener("click", () => { renameGuide.open = true; });
}
window.addEventListener("hashchange", revealRenameGuide);
revealRenameGuide();
