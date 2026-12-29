// Frames da revisão e do histórico: runtime Rune headless, só CPU, sem GPU.
// Cada caso roda um teste de `render_metrics.rs` por processo; os contadores
// (alocações e elementos por quadro) são determinísticos.
// Base e head são binários de teste release; sem as variáveis, os dois usam
// STROBE_HEAD e o resultado é o ruído do próprio harness.
//   cargo test --release --locked -p engineroom-rune --no-run
//   STROBE_BASE=/abs/antes STROBE_HEAD=/abs/depois \
//     bunx strobe bench perf/review-frames.bench.ts --base base --head head --check
import { bench, cli } from "@hona/strobe";

const head = process.env.STROBE_HEAD;
if (!head) throw new Error("defina STROBE_HEAD com o binário de teste release");
const base = process.env.STROBE_BASE ?? head;
const command = (test: string) =>
  `"$REVIEW_FRAMES_BIN" render_metrics::${test} --exact --ignored --nocapture --test-threads=1`;
const target = (binary: string) =>
  cli(command("render_metrics_review_moves"), {
    env: { ENGINE_ROOM_STROBE: "1", REVIEW_FRAMES_BIN: binary },
  });

const frames = (test: string, names: string[]) => ({
  primary: "cpu.work",
  metrics: [
    "run.duration",
    ...names.flatMap((name) => [
      `metric.${name}_allocs`,
      `metric.${name}_elements`,
    ]),
  ],
  run: (ctx: { exec(line: string): Promise<unknown> }) =>
    ctx.exec(command(test)),
});

export default bench({
  targets: { base: target(base), head: target(head) },
  cases: {
    "review-moves": frames("render_metrics_review_moves", [
      "review-moves-80",
      "review-moves-240",
      "review-moves-480",
    ]),
    "review-summary": frames("render_metrics_review_summary", [
      "review-summary-480",
    ]),
    "review-scroll": frames("render_metrics_review_scroll", [
      "review-scroll-480",
    ]),
    history: frames("render_metrics_history", ["history-rebuild-1000"]),
  },
});
