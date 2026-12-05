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
vim.opt.autoread = true
vim.opt.hidden = true
vim.opt.showtabline = 0
if vim.fn.exists('+mousemoveevent') == 1 then vim.opt.mousemoveevent = true end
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

local api = vim.api
local root = vim.fn.getcwd()
local documents = {}
local revision = 1
local lsp_id
local restart_lsp = false
local attach_lsp

local function changed()
    revision = revision + 1
end
api.nvim_create_autocmd('DiagnosticChanged', { callback = changed })

local function attach_all()
    for _, doc in pairs(documents) do
        if api.nvim_buf_is_loaded(doc.buf) then attach_lsp(doc.buf) end
    end
end

local function supports_lsp(buf)
    local extension = vim.fn.fnamemodify(api.nvim_buf_get_name(buf), ':e'):lower()
    return ({ ron = true, json = true, yaml = true, yml = true })[extension] == true
        and vim.fn.executable('autoschematic-lsp') == 1
end

attach_lsp = function(buf)
    if restart_lsp or not supports_lsp(buf) then return end
    lsp_id = vim.lsp.start({
        name = 'autoschematic', cmd = { 'autoschematic-lsp' },
        root_dir = root, cmd_cwd = root,
        on_exit = vim.schedule_wrap(function(_, _, id)
            if id ~= lsp_id then return end
            lsp_id = nil
            if restart_lsp then
                restart_lsp = false
                attach_all()
            end
        end),
    }, { bufnr = buf })
end

local function config_dirty()
    local config = documents['autoschematic.ron']
    return config ~= nil and api.nvim_buf_is_valid(config.buf) and vim.bo[config.buf].modified
end

local function can_write(buf)
    local config = documents['autoschematic.ron']
    return config ~= nil and config.buf == buf and api.nvim_buf_get_name(buf) == config.name
end

local function lock_buffer(buf)
    if vim.bo[buf].buftype ~= '' then return end
    local editable = can_write(buf)
    vim.bo[buf].readonly = not editable
    vim.bo[buf].modifiable = editable
end

api.nvim_create_autocmd({ 'BufReadPost', 'BufNewFile', 'BufEnter' }, {
    callback = function(event) lock_buffer(event.buf) end,
})

api.nvim_create_autocmd('BufWritePre', {
    callback = function(event)
        if not can_write(event.buf) or vim.fn.fnamemodify(event.file, ':p') ~= documents['autoschematic.ron'].name then
            error('Only autoschematic.ron can be saved in Batik')
        end
        local metadata = (vim.uv or vim.loop).fs_lstat(documents['autoschematic.ron'].name)
        if metadata and metadata.type ~= 'file' then
            error('autoschematic.ron must be a regular file')
        end
    end,
})
api.nvim_create_autocmd({ 'FileWritePre', 'FileAppendPre', 'FilterWritePre' }, {
    callback = function() error('Use :write to save autoschematic.ron in Batik') end,
})

local hover = {}
local function dismiss_hover()
    hover.target = nil
    if hover.win and api.nvim_win_is_valid(hover.win) then api.nvim_win_close(hover.win, true) end
    hover.win = nil
end

local function pointer_hover(buf, win, row, col)
    local target = hover.target
    if not target or target.buf ~= buf or target.win ~= win or target.row ~= row or target.col ~= col then return end
    if api.nvim_get_current_win() ~= win or api.nvim_get_current_buf() ~= buf or vim.fn.mode() ~= 'n' then return end
    local client = lsp_id and vim.lsp.get_client_by_id(lsp_id)
    if not client or not client.initialized then return end
    local text = api.nvim_buf_get_lines(buf, row - 1, row, false)[1]
    if not text or col > #text then return end
    local encoding = client.offset_encoding
    local character = col - 1
    if encoding ~= 'utf-8' then
        if vim.fn.has('nvim-0.11') == 1 then
            character = vim.str_utfindex(text, encoding, character)
        else
            local utf32, utf16 = vim.str_utfindex(text, character)
            character = encoding == 'utf-16' and utf16 or utf32
        end
    end
    local params = {
        textDocument = vim.lsp.util.make_text_document_params(buf),
        position = { line = row - 1, character = character },
    }
    local function show(err, response)
        if err or not response or not response.contents or hover.target ~= target
            or api.nvim_get_current_win() ~= win or api.nvim_get_current_buf() ~= buf or vim.fn.mode() ~= 'n' then return end
        local markdown = vim.lsp.util.convert_input_to_markdown_lines(response.contents)
        if #markdown == 0 then return end
        local _, popup = vim.lsp.util.open_floating_preview(markdown, 'markdown', {
            relative = 'mouse', focusable = false, border = 'rounded', max_width = 72,
        })
        hover.win = popup
    end
    if vim.fn.has('nvim-0.11') == 1 then
        client:request('textDocument/hover', params, show, buf)
    else
        client.request('textDocument/hover', params, show, buf)
    end
end

local function track_pointer(buf)
    local m = vim.fn.getmousepos()
    local tracked = hover.target
    if tracked and m.winid == tracked.win and m.line == tracked.row and m.column == tracked.col then return end
    dismiss_hover()
    if m.winid ~= api.nvim_get_current_win() or m.line < 1 or m.column < 1 then return end
    local target = { buf = buf, win = m.winid, row = m.line, col = m.column }
    hover.target = target
    vim.defer_fn(function()
        if hover.target == target then pointer_hover(buf, m.winid, m.line, m.column) end
    end, 500)
end

api.nvim_create_autocmd({ 'BufLeave', 'InsertEnter', 'CursorMoved' }, { callback = dismiss_hover })

local function set_line(buf, line)
    if line > 0 then api.nvim_win_set_cursor(0, { math.min(line, api.nvim_buf_line_count(buf)), 0 }) end
end

local function select_document(path, line)
    local doc = documents[path]
    if not doc or not api.nvim_tabpage_is_valid(doc.tab) or not api.nvim_buf_is_loaded(doc.buf) then return false end
    if api.nvim_get_current_tabpage() ~= doc.tab then
        vim.cmd('stopinsert')
        api.nvim_set_current_tabpage(doc.tab)
    end
    if api.nvim_get_current_buf() ~= doc.buf then api.nvim_set_current_buf(doc.buf) end
    set_line(doc.buf, line)
    return true
end

local function open_document(path, line, editable)
    local buf = vim.fn.bufadd(root .. '/' .. path)
    if next(documents) ~= nil then
        vim.cmd('stopinsert')
        vim.cmd('tabnew')
    end
    documents[path] = { buf = buf, tab = api.nvim_get_current_tabpage(), name = api.nvim_buf_get_name(buf) }
    api.nvim_set_current_buf(buf)
    if editable and vim.bo[buf].filetype == '' then vim.bo[buf].filetype = 'ron' end
    lock_buffer(buf)
    if supports_lsp(buf) then
        attach_lsp(buf)
        vim.keymap.set('n', 'K', function()
            dismiss_hover()
            vim.lsp.buf.hover({ border = 'rounded' })
        end, { buffer = buf, desc = 'Autoschematic hover documentation' })
        vim.keymap.set('n', '<MouseMove>', function() track_pointer(buf) end, { buffer = buf })
        api.nvim_create_autocmd('CursorHold', {
            buffer = buf,
            callback = function()
                if not hover.target and lsp_id then
                    vim.lsp.buf.hover({ focusable = false, border = 'rounded', silent = true })
                end
            end,
        })
    end
    set_line(buf, line)
    changed()
end

local function close_document(path)
    local doc = documents[path]
    if not doc then return end
    if path == 'autoschematic.ron' and config_dirty() then
        error('Save or undo your changes to autoschematic.ron in Neovim first')
    end
    documents[path] = nil
    if api.nvim_tabpage_is_valid(doc.tab) and #api.nvim_list_tabpages() > 1 then
        vim.cmd('tabclose ' .. api.nvim_tabpage_get_number(doc.tab))
    end
    if api.nvim_buf_is_valid(doc.buf) then api.nvim_buf_delete(doc.buf, { force = false }) end
    changed()
end

local function editor_state(seen)
    local state = { dirty = config_dirty(), revision = revision }
    local tab, buffer = api.nvim_get_current_tabpage(), api.nvim_get_current_buf()
    for path, doc in pairs(documents) do
        if doc.tab == tab and doc.buf == buffer then
            state.active_path = path
            break
        end
    end
    if seen == revision then return state end
    local diagnostics = vim.json.decode('[]')
    for path, doc in pairs(documents) do
        if api.nvim_buf_is_loaded(doc.buf) then
            for _, entry in ipairs(vim.diagnostic.get(doc.buf)) do
                table.insert(diagnostics, {
                    path = path, line = entry.lnum + 1, column = entry.col + 1,
                    severity = entry.severity, message = entry.message,
                })
            end
        end
    end
    table.sort(diagnostics, function(a, b)
        if a.path ~= b.path then return a.path < b.path end
        if a.line ~= b.line then return a.line < b.line end
        return a.column < b.column
    end)
    state.diagnostics = diagnostics
    return state
end

function BatikEditor(action, args)
    if action == 'open' then
        open_document(unpack(args))
    elseif action == 'select' then
        return select_document(unpack(args))
    elseif action == 'close' then
        close_document(args[1])
    elseif action == 'refresh' then
        local doc = documents[args[1]]
        if doc and api.nvim_buf_is_loaded(doc.buf) and not vim.bo[doc.buf].modified then
            vim.cmd('checktime ' .. doc.buf)
        end
    elseif action == 'reload_config' then
        local client = lsp_id and vim.lsp.get_client_by_id(lsp_id)
        if client then
            restart_lsp = true
            vim.lsp.stop_client(lsp_id)
        else
            attach_all()
        end
    elseif action == 'save' then
        if can_write(api.nvim_get_current_buf()) then vim.cmd('write') end
    elseif action == 'theme' then
        BatikTheme(args[1])
    elseif action == 'state' then
        return editor_state(args[1])
    elseif action == 'dirty' then
        return config_dirty()
    end
    return vim.NIL
end

vim.diagnostic.config({ virtual_text = false, signs = false, underline = true })
