// ttyd creates its terminal asynchronously after fetching /token.
const ready = new MutationObserver(attach);
ready.observe(document.body, { childList: true, subtree: true });
attach();

function attach() {
    const term = window.term;
    const screen = term?.element?.querySelector('.xterm-screen');
    if (!screen) return;
    ready.disconnect();
    const container = term.element.parentElement;
    Object.assign(term.element.style, { padding: '0', height: '100%' });
    term.element.querySelector('.xterm-viewport').style.overflow = 'hidden';
    screen.style.transformOrigin = 'top left';

    function fit() {
        const { width, height } = container.getBoundingClientRect();
        if (!width || !height || !screen.offsetWidth || !screen.offsetHeight) return;
        const cols = Math.max(2, Math.round((width * term.cols) / screen.offsetWidth));
        const rows = Math.max(1, Math.round((height * term.rows) / screen.offsetHeight));
        if (cols !== term.cols || rows !== term.rows) term.resize(cols, rows);
        // Distribute the fractional cell left over at the edges across the whole grid.
        screen.style.transform = `scale(${width / screen.offsetWidth}, ${height / screen.offsetHeight})`;
    }

    const observer = new ResizeObserver(() => requestAnimationFrame(fit));
    observer.observe(container);
    observer.observe(screen);
    fit();
}
