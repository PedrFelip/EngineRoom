--!nonstrict
-- Coach policy: flag blunders with `??` and show up to four half-moves of the
-- top engine candidate as a variation. All annotation policy lives here in
-- Luau; Rust only validates the result and regenerates legal SAN.

local function san_line(steps, count)
	local parts = {}
	for i = 1, count do
		parts[i] = steps[i].san
	end
	return table.concat(parts, " ")
end

local annotations = {}
for _, move in ipairs(input.moves) do
	if move.classification == "blunder" then
		local note = { ply = move.ply, nag = "??" }
		local steps = move.topLine
		if steps ~= nil and #steps > 0 then
			local count = math.min(#steps, input.options.maxVariationPlies)
			local variation = {}
			for i = 1, count do
				variation[i] = steps[i].uci
			end
			note.variation = variation
			note.commentAfter = "Blunder: melhor linha " .. san_line(steps, count) .. "."
		end
		annotations[#annotations + 1] = note
	end
end

return { annotations = annotations }
