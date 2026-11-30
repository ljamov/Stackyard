// Fills the download buttons with the latest release's installers. Without JavaScript or the GitHub API,
// every button still opens the latest release page.
(function () {
  var REPO = "ljamov/Stackyard";

  function detectOs() {
    var p = ((navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || "").toLowerCase();
    var ua = navigator.userAgent.toLowerCase();
    if (p.indexOf("win") === 0 || ua.indexOf("windows") !== -1) return "windows";
    if (p.indexOf("mac") === 0 || ua.indexOf("mac os") !== -1) return "mac";
    if (p.indexOf("linux") !== -1 || ua.indexOf("linux") !== -1) return ua.indexOf("android") !== -1 ? null : "linux";
    return null;
  }

  var os = detectOs();
  // Installers are built for Windows only for now.
  var primaryAsset = { windows: "setup.exe" };
  document.querySelector("[data-primary-label]").textContent = "Download for Windows";
  if (os && os !== "windows") document.querySelector("[data-primary-note]").textContent = "Windows 10 and 11 · on macOS and Linux, build from source";

  fetch("https://api.github.com/repos/" + REPO + "/releases/latest", { headers: { Accept: "application/vnd.github+json" } })
    .then(function (r) { return r.ok ? r.json() : Promise.reject(r.status); })
    .then(function (release) {
      var assets = release.assets || [];
      function find(suffix) {
        for (var i = 0; i < assets.length; i++) if (assets[i].name.slice(-suffix.length) === suffix) return assets[i];
        return null;
      }
      function mb(bytes) { return (bytes / 1048576).toFixed(0) + " MB"; }

      document.querySelectorAll("[data-asset]").forEach(function (a) {
        var asset = find(a.getAttribute("data-asset"));
        if (!asset) return;
        a.href = asset.browser_download_url;
        a.title = asset.name + " · " + mb(asset.size);
      });

      var main = find(primaryAsset.windows);
      if (main) {
        var btn = document.querySelector("[data-primary]");
        btn.href = main.browser_download_url;
        btn.title = main.name + " · " + mb(main.size);
      }

      var v = release.tag_name || "";
      document.querySelectorAll("[data-version]").forEach(function (el) { el.textContent = "Latest: " + v; });
      document.querySelectorAll("[data-version-short]").forEach(function (el) { el.textContent = v; });
    })
    .catch(function () { /* buttons keep pointing at the releases page */ });

  // Screenshot tabs
  var img = document.getElementById("tour-img");
  var alts = {
    dashboard: "Home: services with memory use, Start all and Stop all, Fix problems and your projects",
    projects: "Projects screen with the New project form and its 14 starters",
    sites: "The Sites screen with three local HTTPS sites",
    preview: "A site's Preview tab at tablet width, with Notes for AI beside it",
    checks: "A site's Checks tab with a broken link, slow pages and missing titles and alt text",
    sync: "Side-by-side browser: the site folder and the server, each file marked Same, Different size or Only on server",
    servers: "A site's Servers & Git tab with its ignore list",
    wordpress: "A WordPress copy of a live site with Pull, Push and its Staging tab",
    import: "Import backup screen: drop a hosting panel backup or a zip with its .sql",
    "move-in": "Move in from another tool: sites found in XAMPP and WordPress Studio",
    services: "Services screen: Caddy, MySQL, PostgreSQL, Mailpit and MongoDB with memory use",
    runtimes: "Runtimes screen with PHP 7.4 to 8.5, three versions installed",
    "php-settings": "PHP settings for one version: limits, OPcache, Xdebug and extensions",
    databases: "Databases screen listing a database's tables",
    webhooks: "Webhooks screen with a caught Stripe webhook opened",
    mcp: "MCP server screen: one-click setup for Claude Desktop, Claude Code, Cursor, Windsurf and VS Code",
    "ai-tools": "AI tools screen: Claude Code, Codex, Gemini CLI and others, installed and opened in a site's folder",
    terminal: "The Terminal with tabs in the bottom panel, opened in a site's folder",
    logs: "The Logs panel with folded similar lines and a Debug bundle button",
    images: "Image optimizer making WebP and AVIF copies of images",
    videos: "Video optimizer making MP4, WebM and GIF copies of videos",
    settings: "Settings screen with updates, beta versions and Roll back, theme and accent color",
    light: "Home in the light theme"
  };
  document.querySelectorAll(".tabs button").forEach(function (b) {
    b.addEventListener("click", function () {
      document.querySelectorAll(".tabs button").forEach(function (o) { o.setAttribute("aria-selected", o === b ? "true" : "false"); });
      var name = b.getAttribute("data-shot");
      img.style.opacity = "0.3";
      var next = new Image();
      next.onload = function () { img.src = next.src; img.alt = alts[name]; img.style.opacity = "1"; };
      next.src = "images/" + name + ".png";
    });
  });
})();
