-- Isolated from user plugins and project-local vim configuration.
vim.opt.modeline = false
vim.opt.exrc = false
vim.opt.termguicolors = true
vim.opt.number = true
vim.opt.laststatus = 0
vim.opt.showmode = false
vim.opt.signcolumn = 'no'
vim.opt.fillchars = { eob = ' ' }
vim.opt.mouse = 'a'
vim.opt.mousemodel = 'extend'
vim.opt.updatetime = 500
vim.cmd('filetype plugin indent on')
vim.cmd('syntax enable')
if vim.filetype then vim.filetype.add({ extension = { ron = 'ron' } }) end

function BatikTheme(p)
    if not p.background then return end
    vim.opt.background = p.light and 'light' or 'dark'
    local groups = {
        Normal = { fg = p.foreground, bg = p.background },
        NormalFloat = { fg = p.foreground, bg = p.background },
        FloatBorder = { fg = p.accent, bg = p.background },
        LineNr = { fg = p.muted, bg = p.background },
        Comment = { fg = p.muted, italic = true },
        String = { fg = p.accent }, Character = { fg = p.accent },
        Identifier = { fg = p.link }, Type = { fg = p.link },
        Function = { fg = p.link }, Statement = { fg = p.accent },
        PreProc = { fg = p.accent }, Constant = { fg = p.warning },
        Special = { fg = p.warning }, Number = { fg = p.warning },
        Visual = { bg = p.selected }, Search = { fg = p.background, bg = p.warning },
        DiagnosticError = { fg = p.warning }, DiagnosticWarn = { fg = p.warning },
    }
    for name, opts in pairs(groups) do vim.api.nvim_set_hl(0, name, opts) end
end
BatikTheme(vim.g.batik_theme or {})

vim.api.nvim_create_autocmd('FileType', {
    pattern = 'ron',
    callback = function()
        -- RON is not shipped by every Neovim runtime. Provide a small fallback.
        if vim.fn.exists('b:current_syntax') == 0 then
            vim.cmd([[
                syntax match ronComment /\/\/.*$/
                syntax region ronComment start=/\/\*/ end=/\*\//
                syntax region ronString start=/"/ skip=/\\./ end=/"/
                syntax match ronNumber /\<\d\+\(\.\d\+\)\?\>/
                syntax match ronType /\<[A-Z][A-Za-z_0-9]*\>/
                syntax keyword ronBoolean true false None Some
                highlight default link ronComment Comment
                highlight default link ronString String
                highlight default link ronNumber Number
                highlight default link ronType Type
                highlight default link ronBoolean Constant
            ]])
        end
    end,
})

vim.api.nvim_create_autocmd('BufReadPost', {
    callback = function(args)
        local extension = vim.fn.fnamemodify(args.file, ':e'):lower()
        if not ({ ron = true, json = true, yaml = true, yml = true })[extension] then return end
        if not vim.lsp or not vim.lsp.start or vim.fn.executable('autoschematic-lsp') ~= 1 then return end
        -- The server resolves prefixes relative to its process directory.
        local root = vim.fn.getcwd()
        local ok, id = pcall(vim.lsp.start, {
            name = 'autoschematic', cmd = { 'autoschematic-lsp' },
            root_dir = root, cmd_cwd = root,
            capabilities = vim.lsp.protocol.make_client_capabilities(),
        }, { bufnr = args.buf })
        if not ok or not id then return end
        vim.diagnostic.config({ virtual_text = false, signs = false, underline = true })
        vim.keymap.set('n', 'K', function() vim.lsp.buf.hover({ border = 'rounded' }) end,
            { buffer = args.buf, desc = 'Autoschematic hover documentation' })
        vim.keymap.set('n', '<MouseMove>', function()
            local mouse = vim.fn.getmousepos()
            if mouse.winid ~= vim.api.nvim_get_current_win() or mouse.line < 1 or mouse.column < 1 then return end
            vim.api.nvim_win_set_cursor(0, { mouse.line, mouse.column - 1 })
        end, { buffer = args.buf })
        -- Hover follows a stationary mouse or keyboard cursor, inside the PTY.
        if vim.fn.exists('+mousemoveevent') == 1 then vim.opt.mousemoveevent = true end
        vim.api.nvim_create_autocmd('CursorHold', {
            buffer = args.buf,
            callback = function() vim.lsp.buf.hover({ focusable = false, border = 'rounded' }) end,
        })
    end,
})
