// Lazy boundary: the renderer, its markdown plugin and the stylesheet live in
// one on-demand chunk. Package names stay here (and nowhere in the eager graph)
// so the entry bundle contains no math-rendering code.
import 'katex/dist/katex.min.css'
import katexModule from 'katex'
import katexPluginModule from '@vscode/markdown-it-katex'

// CommonJS interop: builds expose the callable under .default, dev does not.
const engine = ((katexModule as unknown as { default?: typeof katexModule }).default ?? katexModule) as typeof katexModule
const plugin = ((katexPluginModule as unknown as { default?: typeof katexPluginModule }).default ?? katexPluginModule) as typeof katexPluginModule

export { engine, plugin }
