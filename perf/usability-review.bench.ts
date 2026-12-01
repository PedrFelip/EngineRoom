// Usability scenario on the restored review workspace (200-ply game), release binary.
// Base and head default to the same binary: that run measures the harness noise floor.
// Compare a change with STROBE_BASE=/path/to/before-rune (gitignored under perf/bin/).
// Runs on the session's X server (Xwayland): the app needs the user's GPU and
// accessibility bus. Hyprland re-tiles the windows, so geometry varies per launch.
import { bench, native } from "@hona/strobe";
import workspace from "./data/workspace-review.json";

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
    "review-navigate-200": {
      primary: "cpu.work",
      metrics: ["ui.cpu", "run.duration"],
      async run(ctx) {
        for (let i = 0; i < 100; i += 1) {
          await ctx.page.press("ArrowRight", { burst: true });
        }
      },
      // The run advances 100 plies; the workspace opens at ply 0.
      async reset(ctx) {
        for (let i = 0; i < 100; i += 1) {
          await ctx.page.press("ArrowLeft", { burst: true });
        }
      },
    },
  },
});
