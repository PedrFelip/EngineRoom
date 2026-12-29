--!nonstrict
-- Example custom policy for EngineRoom's "Personalizado" export option.
-- Copy this file (or point the script picker at it) and edit freely.
--
-- Marks mistakes and blunders by the selected player with `?` and a short
-- review note. It works with engine candidate data turned off (the default).
-- The full input/output contract lives in
-- crates/engineroom-rune/src/export/API.md.

local annotations = {}
for _, move in ipairs(input.moves) do
	local challenged = move.classification == "mistake" or move.classification == "blunder"
	if move.color == input.options.focusSide and challenged then
		annotations[#annotations + 1] = {
			ply = move.ply,
			nag = "?",
			commentAfter = "Revise este lance na sua próxima partida.",
		}
	end
end

return { annotations = annotations }
