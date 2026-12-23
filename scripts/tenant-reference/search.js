// SPDX-License-Identifier: LicenseRef-Proprietary
const search = document.getElementById("search");
const links = [...document.querySelectorAll("aside nav a")];
function filterPages() {
  const query = search.value.trim().normalize().toLowerCase();
  let hits = 0;
  for (const link of links) {
    const section = document.getElementById(link.hash.slice(1));
    const visible = section.textContent.normalize().toLowerCase().includes(query);
    section.hidden = link.hidden = !visible;
    if (visible) hits++;
  }
  document.getElementById("empty").hidden = hits > 0;
}
search.addEventListener("input", filterPages);
window.addEventListener("pageshow", filterPages);

// Only carry known topic IDs across languages. Search terms stay on this page.
const alternate = document.querySelector("header a[lang]");
if (alternate) {
  const target = alternate.getAttribute("href");
  const syncTopic = () => {
    const current = links.find(link => link.hash === location.hash && !link.hidden);
    alternate.setAttribute("href", target + (current?.hash ?? ""));
  };
  window.addEventListener("hashchange", syncTopic);
  window.addEventListener("pageshow", syncTopic);
  search.addEventListener("input", syncTopic);
  syncTopic();
}
