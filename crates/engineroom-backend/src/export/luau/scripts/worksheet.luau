--!nonstrict
-- Worksheet policy: place one exact prompt immediately before each challenged
-- move (mistakes and blunders). The script never reads engine candidate data;
-- Rust also withholds `topLine` entirely for this policy, so the engine line
-- cannot be disclosed through comments or variations.

local PROMPT = "Exercício: qual é o melhor lance? (não consulte a linha do motor)"

local annotations = {}
for _, move in ipairs(input.moves) do
	if move.classification == "blunder" or move.classification == "mistake" then
		annotations[#annotations + 1] = {
			ply = move.ply,
			commentBefore = PROMPT,
		}
	end
end

return { annotations = annotations }
