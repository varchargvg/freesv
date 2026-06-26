return {
	{
		"binbandit/achroma.nvim",
		lazy = false,
		priority = 1000,
		config = function()
			vim.cmd.colorscheme("achroma")
		end,
	},
}
