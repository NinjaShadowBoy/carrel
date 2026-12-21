import type { LanguageSupport } from '@codemirror/language'

export interface CodeLangSpec {
  id: string
  label: string
  indentUnit: string
  tabSize: number
  load: () => Promise<LanguageSupport>
}

async function loadSimpleMode(
  start: import('@codemirror/legacy-modes/mode/simple-mode').Rule[],
  commentLine = '#',
): Promise<LanguageSupport> {
  const [{ LanguageSupport, StreamLanguage }, { simpleMode }] = await Promise.all([
    import('@codemirror/language'),
    import('@codemirror/legacy-modes/mode/simple-mode'),
  ])
  const mode = simpleMode({ start })
  return new LanguageSupport(StreamLanguage.define({ ...mode, languageData: { commentTokens: { line: commentLine } } }))
}

const SPECS: Record<string, CodeLangSpec> = {
  python: {
    id: 'python',
    label: 'Python',
    indentUnit: '    ',
    tabSize: 4,
    load: async () => (await import('@codemirror/lang-python')).python(),
  },
  cpp: {
    id: 'cpp',
    label: 'C / C++',
    indentUnit: '    ',
    tabSize: 4,
    load: async () => (await import('@codemirror/lang-cpp')).cpp(),
  },
  rust: {
    id: 'rust',
    label: 'Rust',
    indentUnit: '    ',
    tabSize: 4,
    load: async () => (await import('@codemirror/lang-rust')).rust(),
  },
  java: {
    id: 'java',
    label: 'Java',
    indentUnit: '    ',
    tabSize: 4,
    load: async () => (await import('@codemirror/lang-java')).java(),
  },
  sql: {
    id: 'sql',
    label: 'SQL',
    indentUnit: '    ',
    tabSize: 4,
    load: async () => (await import('@codemirror/lang-sql')).sql(),
  },
  javascript: {
    id: 'javascript',
    label: 'JavaScript',
    indentUnit: '  ',
    tabSize: 2,
    load: async () => (await import('@codemirror/lang-javascript')).javascript(),
  },
  typescript: {
    id: 'typescript',
    label: 'TypeScript',
    indentUnit: '  ',
    tabSize: 2,
    load: async () => (await import('@codemirror/lang-javascript')).javascript({ typescript: true }),
  },
  go: {
    id: 'go',
    label: 'Go',
    indentUnit: '\t',
    tabSize: 4,
    load: async () => {
      const [{ LanguageSupport, StreamLanguage }, { go }] = await Promise.all([
        import('@codemirror/language'),
        import('@codemirror/legacy-modes/mode/go'),
      ])
      return new LanguageSupport(StreamLanguage.define(go))
    },
  },
  ruby: {
    id: 'ruby',
    label: 'Ruby',
    indentUnit: '  ',
    tabSize: 2,
    load: async () => {
      const [{ LanguageSupport, StreamLanguage }, { ruby }] = await Promise.all([
        import('@codemirror/language'),
        import('@codemirror/legacy-modes/mode/ruby'),
      ])
      return new LanguageSupport(StreamLanguage.define(ruby))
    },
  },
  csharp: {
    id: 'csharp',
    label: 'C#',
    indentUnit: '    ',
    tabSize: 4,
    load: async () => {
      const [{ LanguageSupport, StreamLanguage }, { csharp }] = await Promise.all([
        import('@codemirror/language'),
        import('@codemirror/legacy-modes/mode/clike'),
      ])
      return new LanguageSupport(StreamLanguage.define(csharp))
    },
  },
  php: {
    id: 'php',
    label: 'PHP',
    indentUnit: '    ',
    tabSize: 4,
    load: () =>
      loadSimpleMode([
        { regex: /(?:\/\/|#).*$/, token: 'comment' },
        { regex: /\/\*[\s\S]*?\*\//, token: 'comment' },
        { regex: /"(?:[^\\]|\\.)*?"|'(?:[^\\]|\\.)*?'/, token: 'string' },
        { regex: /\$[a-zA-Z_]\w*/, token: 'variableName' },
        { regex: /<\?(?:php)?|\?>/, token: 'meta' },
        { regex: /\b(?:function|return|if|else|elseif|endif|while|for|foreach|as|do|switch|case|default|break|continue|class|interface|trait|enum|public|private|protected|static|final|abstract|new|extends|implements|use|namespace|try|catch|finally|throw|match|fn|echo|print|true|false|null|array|int|float|string|bool|void|mixed)\b/i, token: 'keyword' },
        { regex: /\b\d+(?:_\d+)*(?:\.\d+)?\b/, token: 'number' },
        { regex: /[a-zA-Z_]\w*(?=\s*\()/, token: 'variableName.function' },
      ], '//'),
  },
  elixir: {
    id: 'elixir',
    label: 'Elixir',
    indentUnit: '  ',
    tabSize: 2,
    load: () =>
      loadSimpleMode([
        { regex: /#.*$/, token: 'comment' },
        { regex: /"(?:[^\\]|\\.)*?"|'(?:[^\\]|\\.)*?'/, token: 'string' },
        { regex: /\b(?:def|defp|defmodule|defstruct|do|end|if|else|unless|case|cond|when|fn|with|for|import|alias|use|require|try|rescue|catch|after|raise|true|false|nil|and|or|not|in)\b/, token: 'keyword' },
        { regex: /:[a-zA-Z_][\w?!]*/, token: 'atom' },
        { regex: /\b[A-Z][\w]*\b/, token: 'typeName' },
        { regex: /\b\d+(?:_\d+)*(?:\.\d+)?\b/, token: 'number' },
        { regex: /[a-z_][\w?!]*(?=\s*\()/, token: 'variableName.function' },
      ]),
  },
  shell: {
    id: 'shell',
    label: 'Shell',
    indentUnit: '  ',
    tabSize: 2,
    load: async () => {
      const [{ LanguageSupport, StreamLanguage }, { shell }] = await Promise.all([
        import('@codemirror/language'),
        import('@codemirror/legacy-modes/mode/shell'),
      ])
      return new LanguageSupport(StreamLanguage.define(shell))
    },
  },
  makefile: {
    id: 'makefile',
    label: 'Makefile',
    indentUnit: '\t',
    tabSize: 4,
    load: () =>
      loadSimpleMode([
        { regex: /#.*$/, token: 'comment' },
        { regex: /^[a-zA-Z0-9_.\-/]+(?=\s*:)/, token: 'variableName.function', sol: true },
        { regex: /\$\([^)]+\)|\$\{[^}]+\}|\$[@<^?*]/, token: 'variableName' },
        { regex: /"(?:[^\\]|\\.)*?"|'(?:[^\\]|\\.)*?'/, token: 'string' },
        { regex: /\b(?:ifeq|ifneq|ifdef|ifndef|else|endif|include|export|define|endef|override)\b|\.PHONY/, token: 'keyword' },
      ]),
  },
  yaml: {
    id: 'yaml',
    label: 'YAML',
    indentUnit: '  ',
    tabSize: 2,
    load: async () => {
      const [{ LanguageSupport, StreamLanguage }, { yaml }] = await Promise.all([
        import('@codemirror/language'),
        import('@codemirror/legacy-modes/mode/yaml'),
      ])
      return new LanguageSupport(StreamLanguage.define(yaml))
    },
  },
}

const ALIASES: Record<string, string> = {
  py: 'python', python: 'python', python3: 'python',
  c: 'cpp', cpp: 'cpp', 'c++': 'cpp', cc: 'cpp', cxx: 'cpp', h: 'cpp', hpp: 'cpp', hh: 'cpp',
  rs: 'rust', rust: 'rust',
  java: 'java',
  sql: 'sql', plsql: 'sql', sqlite: 'sql', postgres: 'sql', postgresql: 'sql',
  js: 'javascript', javascript: 'javascript', mjs: 'javascript', cjs: 'javascript',
  ts: 'typescript', typescript: 'typescript', mts: 'typescript', cts: 'typescript',
  ex: 'elixir', exs: 'elixir', elixir: 'elixir',
  go: 'go', golang: 'go',
  rb: 'ruby', ruby: 'ruby',
  cs: 'csharp', 'c#': 'csharp', csharp: 'csharp',
  php: 'php', php8: 'php',
  sh: 'shell', bash: 'shell', zsh: 'shell', shell: 'shell',
  make: 'makefile', makefile: 'makefile', mk: 'makefile',
  yml: 'yaml', yaml: 'yaml',
}

export function resolveCodeLang(lang?: string | null): CodeLangSpec | null {
  if (!lang) return null
  const key = lang.trim().toLowerCase()
  const canonical = ALIASES[key]
  return canonical ? (SPECS[canonical] ?? null) : null
}
