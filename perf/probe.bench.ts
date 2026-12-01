import { bench, native } from "@hona/strobe";

export default bench({
  targets: {
    app: native("./target/debug/engineroom-rune", {
      display: "x11",
      env: { ENGINE_ROOM_STARTUP_METRICS: "1", XDG_DATA_HOME: "{home}/data" },
    }),
  },
  cases: {
    "probe-click": {
      primary: "cpu.work",
      metrics: ["run.duration", "ui.cpu"],
      launch: {
        until: { milestone: "up" },
        milestones: { up: { match: "ENGINE_ROOM_READY", in: "output" } },
        timeout: 30_000,
      },
      run: async (ctx) => {
        await ctx.page.click("play-nav");
        await ctx.page.click("history-nav");
      },
    },
  },
});
