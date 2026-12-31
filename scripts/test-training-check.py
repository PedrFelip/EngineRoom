"""Regression tests for the training headless checker (no renderer or GPU needed)."""
import contextlib
import importlib.util
import io
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("training_check", Path(__file__).with_name("check-training.py"))
checker = importlib.util.module_from_spec(spec)
spec.loader.exec_module(checker)


def element(key, rect=None, role="", text=None, label=None, focusable=True):
    value = {
        "key": key,
        "path": key,
        "rect": rect or [100, 100, 40, 36],
        "opacity": 1,
        "focusable": focusable,
        "focused": False,
        "role": role,
    }
    if text is not None:
        value["text"] = text
    if label is not None:
        value["label"] = label
    return value


def control(key):
    return element(key, role="button")


def ax_node(key, role="button", name=None):
    return {
        "key": key,
        "role": role,
        "name": name or key.replace("-", " "),
        "actions": ["click", "focus"],
        "states": [],
        "bounds": [100, 100, 40, 36],
        "children": [],
    }


def squares(board):
    x, y, size, _ = board
    side = size / 8
    return [
        element(f"square-{i}", [x + (i % 8) * side, y + (i // 8) * side, side, side],
                role="button", focusable=True)
        for i in range(64)
    ]


def add_controls(tree, keys):
    for key in keys:
        tree["elements"].append(control(key))
        tree["accessibility"]["children"].append(ax_node(key))


def drop_control(tree, key):
    tree["elements"] = [e for e in tree["elements"] if e.get("key") != key]
    tree["accessibility"]["children"] = [n for n in tree["accessibility"]["children"] if n.get("key") != key]


def replace_text(tree, prefix, value):
    for e in tree["elements"]:
        if str(e.get("text", "")).startswith(prefix):
            e["text"] = value


def tree(phase, wide=True):
    width, height = (1440, 1080) if wide else (720, 560)
    if phase == "gate":
        return {
            "viewport": [width, height],
            "elements": [
                element("training-header", [0, 0, width, 48]),
                element("training-gate", [100, 100, 320, 200]),
                control("training-exit"),
                element("gate-text", [100, 320, 320, 20], text="Treino indisponível"),
                element("gate-player", [100, 340, 320, 20], text="Jogador selecionado: brancas."),
            ],
            "accessibility": {"children": [ax_node("training-exit")]},
            "warnings": [],
        }
    if phase == "summary":
        return {
            "viewport": [width, height],
            "elements": [
                element("training-header", [0, 0, width, 48]),
                element("training-summary", [100, 100, 320, 200]),
                control("training-exit"),
                control("training-controls"),
                control("training-open-0"),
                element("summary-title", [100, 320, 320, 20], text="Resultado do treino"),
                element("summary-white", [100, 340, 320, 20], text="Brancas: 1 resolvido"),
                element("summary-solved", [100, 360, 320, 20], text="Resolvidos"),
            ],
            "accessibility": {"children": [ax_node("training-exit"), ax_node("training-open-0")]},
            "warnings": [],
        }
    if phase == "review":
        board = [300, 80, 400, 400]
        return {
            "viewport": [width, height],
            "elements": [
                element("chessboard", board), *squares(board),
                element("review-inspector", [720, 80, 320, 500]),
                element("review-summary", [720, 100, 300, 300]),
            ],
            "accessibility": {"children": [ax_node("first"), ax_node("next")]},
            "warnings": [],
        }

    board = [320, 80, 400, 400] if wide else [120, 90, 320, 320]
    if wide:
        panel = [740, 80, 320, 500]
        layout = element("training-workspace", [300, 60, 760, 540])
    else:
        panel = [100, 430, 320, 300]
        layout = element("training-scroll", [100, 70, 340, 700])
    base = phase.split("-")[0]
    phase_text = checker.PHASE_TEXT[base]
    text_x = 740 if wide else 100
    verdict_y = 200 if wide else 430
    result = {
        "viewport": [width, height],
        "elements": [
            element("training-header", [0, 0, width, 48]),
            element("training-header-status", [10, 24, 200, 18], text="Avaliando seu lance…"),
            element("training-board", [board[0] - 20, board[1] - 20, board[2] + 40, board[3] + 60]),
            element("chessboard", board),
            *squares(board),
            layout,
            element("training-panel", panel),
            element("training-side-filter", [text_x, 140, 300, 28], role="radiogroup", label="training-side-filter"),
            element(checker.PHASE_KEYS[base], [text_x, verdict_y, 300, 20], text=phase_text),
        ],
        "accessibility": {"children": [ax_node("training-side-filter", role="radiogroup")]},
        "warnings": [],
    }
    if not wide:
        result["elements"].append(element("training-controls", [100, 470, 300, 36], focusable=False))
    if phase == "revealed":
        result["elements"] += [
            element("best", [text_x, 240, 300, 20], text="Melhor lance: Nf3"),
            element("pv", [text_x, 270, 300, 20], text="Linha: Nf3 e5 Be2"),
            element("training-pv-controls", [text_x, 300, 300, 36], role="group", focusable=False),
        ]
    add_controls(result, ["training-exit", *checker.PHASE_CONTROLS[phase][0]])
    return result


class TrainingCheckerTests(unittest.TestCase):
    def test_all_phases_valid_at_both_sizes(self):
        for phase in checker.PHASE_CONTROLS:
            for wide in (True, False):
                with self.subTest(phase=phase, wide=wide):
                    self.assertEqual(checker.check_tree(tree(phase, wide), phase), [])

    def test_missing_square_detected(self):
        sample = tree("concealed")
        sample["elements"] = [e for e in sample["elements"] if e.get("key") != "square-0"]
        self.assertTrue(any("64 board squares" in e for e in checker.check_tree(sample, "concealed")))

    def test_missing_required_control_detected(self):
        for phase in ("concealed", "feedback", "revealed"):
            sample = tree(phase)
            drop_control(sample, "training-exit")
            errors = checker.check_tree(sample, phase)
            self.assertTrue(any("training-exit" in e for e in errors), (phase, errors))

    def test_leaked_review_controls_are_detected(self):
        for key in ("candidate-arrow-0", "candidate-0", "evaluation-score",
                    "position-evaluation", "evaluation-meter", "move-feedback",
                    "move-list", "move-12", "review-inspector", "branches-4",
                    "variation-0-move-1", "start-training"):
            with self.subTest(key=key):
                sample = tree("concealed")
                sample["elements"].append(element(key))
                errors = checker.check_tree(sample, "concealed")
                self.assertTrue(any("leaked" in e and key in e for e in errors), (key, errors))

    def test_leaked_classification_badge_is_detected(self):
        sample = tree("feedback")
        sample["accessibility"]["children"].append(
            {"key": "badge", "role": "img", "name": "Erro", "actions": [], "states": [], "bounds": [0, 0, 22, 22]}
        )
        self.assertTrue(any("classification badge" in e for e in checker.check_tree(sample, "feedback")))

    def test_reveal_requires_real_san_and_continuation(self):
        self.assertEqual(checker.check_tree(tree("revealed"), "revealed"), [])
        for best, pv, expected in (
            ("—", "Nf3 e5", "placeholder best move"),
            ("Nf3", "—", "placeholder continuation"),
            ("Nf3", "Nf3", "no follow-up"),
            ("Nf3", "e4 e5", "does not start with the best move"),
            ("Nf3", "Nf3 foo", "non-SAN token"),
            ("?", "Nf3 e5", "not SAN"),
        ):
            with self.subTest(best=best, pv=pv):
                sample = tree("revealed")
                replace_text(sample, "Melhor lance:", f"Melhor lance: {best}")
                replace_text(sample, "Linha:", f"Linha: {pv}")
                errors = checker.check_tree(sample, "revealed")
                self.assertTrue(any(expected in e for e in errors), (best, pv, errors))

    def test_reveal_control_is_one_way(self):
        sample = tree("revealed")
        add_controls(sample, ["training-reveal"])
        self.assertTrue(any("must not expose training-reveal" in e for e in checker.check_tree(sample, "revealed")))
        sample = tree("concealed")
        drop_control(sample, "training-reveal")
        self.assertTrue(any("Missing" in e and "training-reveal" in e for e in checker.check_tree(sample, "concealed")))

    def test_concealed_phase_leaks_solution_text(self):
        sample = tree("concealed")
        sample["elements"].append(element("leak", text="Linha: Nf3 e5"))
        self.assertTrue(any("leaked the revealed solution" in e for e in checker.check_tree(sample, "concealed")))

    def test_gate_scene(self):
        self.assertEqual(checker.check_tree(tree("gate"), "gate"), [])
        sample = tree("gate")
        sample["elements"].append(element("chessboard", [100, 400, 320, 320]))
        self.assertTrue(any("must not render a chessboard" in e for e in checker.check_tree(sample, "gate")))
        sample = tree("gate")
        drop_control(sample, "training-exit")
        self.assertTrue(any("training-exit" in e for e in checker.check_tree(sample, "gate")))
        sample = tree("gate")
        sample["elements"].append(element("training-panel"))
        self.assertTrue(any("Gate leaked challenge control" in e for e in checker.check_tree(sample, "gate")))

    def test_review_return_scene(self):
        self.assertEqual(checker.check_tree(tree("review"), "review"), [])
        sample = tree("review")
        sample["elements"].append(element("training-panel"))
        self.assertTrue(any("still shows training-panel" in e for e in checker.check_tree(sample, "review")))
        sample = tree("review")
        sample["elements"] = [e for e in sample["elements"] if e.get("key") != "review-inspector"]
        self.assertTrue(any("review-inspector" in e for e in checker.check_tree(sample, "review")))

    def test_phase_controls_are_scoped(self):
        sample = tree("feedback-miss")
        drop_control(sample, "training-retry")
        self.assertTrue(any("training-retry" in e for e in checker.check_tree(sample, "feedback-miss")))
        sample = tree("feedback")
        add_controls(sample, ["training-skip"])
        self.assertTrue(any("must not expose training-skip" in e for e in checker.check_tree(sample, "feedback")))
        sample = tree("evaluating")
        add_controls(sample, ["training-next"])
        self.assertTrue(any("must not expose training-next" in e for e in checker.check_tree(sample, "evaluating")))
        sample = tree("concealed")
        sample["elements"].append(element("training-revealed"))
        self.assertTrue(any("leaked training-revealed" in e for e in checker.check_tree(sample, "concealed")))

    def test_panel_overlap_and_short_control_fail(self):
        sample = tree("concealed")
        next(e for e in sample["elements"] if e["key"] == "training-panel")["rect"] = [400, 80, 320, 500]
        self.assertTrue(any("overlaps the board" in e for e in checker.check_tree(sample, "concealed")))
        sample = tree("concealed")
        next(e for e in sample["elements"] if e["key"] == "training-exit")["rect"] = [100, 100, 40, 24]
        self.assertTrue(any("target too short" in e for e in checker.check_tree(sample, "concealed")))

    def test_control_clipped_below_viewport_fails(self):
        for wide in (True, False):
            with self.subTest(wide=wide):
                sample = tree("concealed", wide)
                height = sample["viewport"][1]
                next(e for e in sample["elements"] if e["key"] == "training-reveal")["rect"] = [
                    100, height - 10, 172, 36
                ]
                errors = checker.check_tree(sample, "concealed")
                self.assertTrue(any("exceeds viewport height" in e and "training-reveal" in e for e in errors), errors)

    def test_compact_interaction_cases_cover_the_flow(self):
        compact = {name: phase for name, phase in checker.CASES.items()
                   if name.startswith("training-compact-interaction-")}
        self.assertEqual(
            compact,
            {
                "training-compact-interaction-0.7": "concealed",
                "training-compact-interaction-0.95": "concealed",
                "training-compact-interaction-1.0": "concealed",
                "training-compact-interaction-1.3": "concealed",
                "training-compact-interaction-1.7": "revealed",
                "training-compact-interaction-1.9": "revealed",
                "training-compact-interaction-2.0": "revealed",
                "training-compact-interaction-2.2": "revealed",
                "training-compact-interaction-2.75": "concealed",
                "training-compact-interaction-3.0": "concealed",
                "training-compact-interaction-3.2": "concealed",
                "training-compact-interaction-4.0": "review",
            },
        )
        for name, phase in compact.items():
            with self.subTest(name=name):
                self.assertEqual(checker.check_tree(tree(phase), phase), [])

    def test_summary_scene_requires_counts_and_review_links(self):
        self.assertEqual(checker.check_tree(tree("summary"), "summary"), [])
        sample = tree("summary")
        drop_control(sample, "training-open-0")
        self.assertTrue(any("open in review" in e for e in checker.check_tree(sample, "summary")))
        sample = tree("summary")
        sample["elements"].append(element("chessboard", [100, 400, 320, 320]))
        self.assertTrue(any("must not render" in e for e in checker.check_tree(sample, "summary")))

    def test_gate_explains_selected_player_without_incomplete_alternate(self):
        sample = tree("gate")
        add_controls(sample, ["training-opposite-side"])
        self.assertTrue(any("must not offer the opposite side" in e
                            for e in checker.check_tree(sample, "gate")))
        sample = tree("gate")
        sample["elements"].append(
            element("gate-opposite", [100, 360, 320, 20], text="Treinar lances das pretas"))
        self.assertTrue(any("opposite-side training copy" in e
                            for e in checker.check_tree(sample, "gate")))
        sample = tree("gate")
        sample["elements"] = [e for e in sample["elements"]
                              if not str(e.get("text", "")).startswith("Jogador selecionado")]
        self.assertTrue(any("selected player" in e for e in checker.check_tree(sample, "gate")))

    def test_compact_verdict_sits_between_board_and_controls(self):
        for phase in ("concealed", "evaluating", "feedback", "feedback-miss", "revealed"):
            self.assertEqual(checker.check_compact_verdict(tree(phase, wide=False), phase), [])
        for y in (380, 460):
            sample = tree("feedback", wide=False)
            next(e for e in sample["elements"] if e["key"] == "training-feedback")["rect"][1] = y
            self.assertTrue(any("covered" in e for e in checker.check_compact_verdict(sample, "feedback")))

    def test_main_fails_without_artifacts(self):
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory)
            with patch.object(checker, "ARTIFACTS", output), patch.object(checker, "REPORT", output / "training"), \
                 patch("sys.argv", ["check-training.py"]), contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(checker.main(), 1)
            report = json.loads((output / "training" / "report.json").read_text())
            self.assertEqual(report["cases"], len(checker.CASES))
            self.assertEqual(report["failed"], len(checker.CASES))

    def test_main_passes_with_valid_trees(self):
        with tempfile.TemporaryDirectory() as directory:
            output = Path(directory)
            pairs = {name: role for pair in checker.MOTION_PAIRS
                     for name, role in ((pair[0], "early"), (pair[1], "late"), (pair[2], "settled"))}
            for case, phase in checker.CASES.items():
                sample = tree(phase, wide=not case.endswith("-720x560"))
                if pairs.get(case) in ("early", "late"):
                    x = 100 if pairs[case] == "early" else 200
                    sample["elements"].append(element(checker.MOVING_KEY, [x, 100, 74, 74]))
                if case in ("training-interaction-0.75", "training-interaction-2.75",
                            "training-compact-interaction-0.7", "training-compact-interaction-2.75"):
                    sample["elements"].append(element("turn-cue", text="Sua vez · brancas"))
                    sample["elements"].append(element("previous", text="Lance anterior: e4"))
                (output / f"{case}.json").write_text(json.dumps(sample))
                (output / f"{case}.png").write_bytes(b"png")
            with patch.object(checker, "ARTIFACTS", output), patch.object(checker, "REPORT", output / "training"), \
                 patch("sys.argv", ["check-training.py"]), contextlib.redirect_stdout(io.StringIO()):
                self.assertEqual(checker.main(), 0)
            report = json.loads((output / "training" / "report.json").read_text())
            self.assertEqual(report["failed"], 0)

    def test_motion_checks_require_interpolation_and_settling(self):
        early, late, settled = checker.MOTION_PAIRS[0]
        base = tree("concealed")
        trees = {early: base, late: json.loads(json.dumps(base)), settled: tree("concealed")}
        errors = []
        checker.check_motion(trees, errors)
        self.assertTrue(any("missing moving-piece overlay" in e for e in errors), errors)

        trees[early]["elements"].append(element(checker.MOVING_KEY, [100, 100, 74, 74]))
        trees[late]["elements"].append(element(checker.MOVING_KEY, [100, 100, 74, 74]))
        errors = []
        checker.check_motion(trees, errors)
        self.assertTrue(any("did not interpolate" in e for e in errors), errors)

        trees[late]["elements"][-1]["rect"] = [200, 100, 74, 74]
        trees[settled]["elements"].append(element(checker.MOVING_KEY, [200, 100, 74, 74]))
        errors = []
        checker.check_motion(trees, errors)
        self.assertTrue(any("still visible after" in e for e in errors), errors)


if __name__ == "__main__":
    unittest.main()
