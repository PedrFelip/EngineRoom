// Usability scenarios on the restored play workspace (15 sessions), release binary.
// Base and head default to the same binary: that run measures the harness noise floor.
// Compare a change with STROBE_BASE=/path/to/before-rune (gitignored under perf/bin/).
// Runs on the session's X server (Xwayland): the app needs the user's GPU and
// accessibility bus. Hyprland re-tiles the windows, so geometry varies per launch.
import { bench, native } from "@hona/strobe";
import workspace from "./data/workspace-15.json";

const files = {
  "data/engineroom/workspace.json": workspace,
  "data/engineroom/preferences.json": {
    version: 1,
    preferences: { sound: false },
  },
};
const env = {
  DBUS_SESSION_BUS_ADDRESS: "unix:path=/run/user/1000/bus",
  XDG_DATA_HOME: "{home}/data",
  ENGINE_ROOM_STARTUP_METRICS: "1",
};

const exe = process.env.STROBE_HEAD ?? "./target/release/engineroom-rune";
const baseExe = process.env.STROBE_BASE ?? exe;

export default bench({
  targets: {
    base: native(baseExe, {
      display: "x11",
      unset: ["WAYLAND_DISPLAY", "WAYLAND_SOCKET"],
      env: { ...env, ENGINE_ROOM_STROBE_ROLE: "base" },
      files,
      viewport: [1220, 900],
    }),
    head: native(exe, {
      display: "x11",
      unset: ["WAYLAND_DISPLAY", "WAYLAND_SOCKET"],
      env: { ...env, ENGINE_ROOM_STROBE_ROLE: "head" },
      files,
      viewport: [1220, 900],
    }),
  },
  cases: {
    "dock-switch": {
      primary: "cpu.work",
      metrics: ["ui.cpu", "run.duration"],
      // The desktop compositor re-tiles strobe's windows (layout can go compact
      // mid-block), which trips the reset check without being the case's doing.
      resetCheck: false,
      async run(ctx) {
        // The desktop can retile the window with only two session rows visible.
        for (let i = 0; i < 11; i += 1) {
          await ctx.page.click(i % 2 === 0 ? "play-session-2" : "play-session-1");
        }
      },
      // The run leaves session 2 active; the workspace opens on session 1.
      async reset(ctx) {
        await ctx.page.click("play-session-1");
      },
    },
    "page-cycle": {
      primary: "cpu.work",
      metrics: ["ui.cpu", "run.duration"],
      // Same desktop-tiling caveat as dock-switch.
      resetCheck: false,
      async run(ctx) {
        for (const key of [
          "play-nav",
          "history-nav",
          "home-nav",
          "settings-nav",
          "play-nav",
          "home-nav",
        ]) {
          await ctx.page.click(key);
        }
      },
      // The run ends on Home; the workspace opens on Play with session 1's board.
      async reset(ctx) {
        await ctx.page.click("play-session-1");
      },
    },
  },
});
