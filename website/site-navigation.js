const header = document.querySelector('.site-header');
const navigation = header.querySelector('.section-nav');
const tabStrip = navigation.querySelector('.section-nav-links');
const mobileActions = header.querySelector('.site-actions');
const desktopActions = navigation.querySelector('.section-nav-actions');
const picker = header.querySelector('.language-picker');
const menuToggle = header.querySelector('.nav-toggle');
const mobileLayout = matchMedia('(width < 768px)');
const links = [...navigation.querySelectorAll('a[href^="#"]')];
const sections = links.map((link) => document.getElementById(link.hash.slice(1)));
const page = document.documentElement;
const scrollKeys = new Set(['ArrowUp', 'ArrowDown', 'PageUp', 'PageDown', 'Home', 'End', ' ']);
let current = links[0];
let pending;
let requestedSection;
let wasAtBottom = false;
let revealAfterResize = true;
let revealTimer;

function setMenuOpen(open, returnFocus = false) {
  header.toggleAttribute('data-menu-open', open);
  menuToggle.setAttribute('aria-expanded', String(open));
  if (returnFocus) menuToggle.focus();
}

function closeOutsideMenu(event) {
  if (header.hasAttribute('data-menu-open') && !navigation.contains(event.target) && !menuToggle.contains(event.target)) {
    setMenuOpen(false);
  }
}

function placeLanguagePicker() {
  setMenuOpen(false);
  const actions = mobileLayout.matches ? mobileActions : desktopActions;
  if (picker.parentElement !== actions) actions.prepend(picker);
}

placeLanguagePicker();
mobileLayout.addEventListener('change', placeLanguagePicker);
menuToggle.addEventListener('click', () => setMenuOpen(!header.hasAttribute('data-menu-open')));
document.addEventListener('pointerdown', closeOutsideMenu);
document.addEventListener('focusin', closeOutsideMenu);
header.addEventListener('keydown', (event) => {
  if (event.key === 'Escape' && !event.defaultPrevented && header.hasAttribute('data-menu-open')) {
    event.preventDefault();
    setMenuOpen(false, true);
  }
});

function revealActiveTab() {
  clearTimeout(revealTimer);
  revealTimer = setTimeout(() => {
    revealTimer = undefined;
    const scroller = mobileLayout.matches ? navigation : tabStrip;
    if (!scroller.contains(current) || scroller.scrollWidth <= scroller.clientWidth) return;
    const strip = scroller.getBoundingClientRect();
    const tab = current.getBoundingClientRect();
    if (tab.left < strip.left || tab.right > strip.right) {
      const offset = tab.left < strip.left ? tab.left - strip.left - 3 : tab.right - strip.right + 3;
      scroller.scrollBy({ left: offset, behavior: 'instant' });
    }
  }, 120);
}

function updateActiveSection() {
  pending = undefined;
  const navBottom = header.getBoundingClientRect().bottom;
  const threshold = navBottom + 20;
  const sectionTops = sections.map((section) => section.getBoundingClientRect().top);
  const firstAhead = sectionTops.findIndex((top) => top > threshold);
  let active = links[firstAhead === -1 ? links.length - 1 : Math.max(0, firstAhead - 1)];

  // A clicked section near the footer can land below the tracking line when scrolling is clamped.
  const atBottom = window.scrollY > 0 && page.scrollHeight - page.clientHeight - window.scrollY <= 2;
  if (wasAtBottom && !atBottom) requestedSection = undefined;
  if (atBottom) {
    const requestedTop = sectionTops[requestedSection];
    active = requestedTop >= navBottom - 1 && requestedTop < page.clientHeight ? links[requestedSection] : links.at(-1);
  }
  wasAtBottom = atBottom;

  if (active !== current) {
    current.removeAttribute('aria-current');
    active.setAttribute('aria-current', 'location');
    current = active;
    revealActiveTab();
  } else if (revealAfterResize) {
    revealActiveTab();
  }
  revealAfterResize = false;
}

function scheduleUpdate() {
  pending ??= requestAnimationFrame(updateActiveSection);
}

function openLinkedAnswer() {
  const answer = document.getElementById(location.hash.slice(1));
  if (answer instanceof HTMLDetailsElement) answer.open = true;
  requestedSection = sections.findIndex((section) => section.contains(answer));
  scheduleUpdate();
}

function resumeScrollTracking() {
  requestedSection = undefined;
  scheduleUpdate();
}

navigation.addEventListener('click', (event) => {
  if (event.defaultPrevented || event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) return;
  const link = event.target.closest('a');
  if (!link) return;
  const index = links.indexOf(link);
  if (index === -1) {
    if (header.hasAttribute('data-menu-open')) setMenuOpen(false, true);
    return;
  }

  event.preventDefault();
  setMenuOpen(false);
  requestedSection = index;
  clearTimeout(revealTimer);
  revealTimer = undefined;
  if (location.hash !== link.hash) history.pushState(null, '', link.hash);
  const section = sections[index];
  section.tabIndex = -1;
  section.focus({ preventScroll: true });
  const margin = Number.parseFloat(getComputedStyle(section).scrollMarginBlockStart);
  window.scrollTo({
    top: section.getBoundingClientRect().top + window.scrollY - margin,
    behavior: getComputedStyle(page).scrollBehavior,
  });
  scheduleUpdate();
});

const layout = new ResizeObserver(() => {
  const height = `${Math.ceil(header.getBoundingClientRect().height)}px`;
  if (page.style.getPropertyValue('--section-nav-height') !== height) {
    page.style.setProperty('--section-nav-height', height);
  }
  revealAfterResize = true;
  scheduleUpdate();
});
layout.observe(header);
layout.observe(tabStrip);
for (const link of links) layout.observe(link);
layout.observe(document.querySelector('main'));
window.addEventListener('scroll', () => {
  scheduleUpdate();
  // Horizontal tab scrolling waits for the vertical anchor animation to settle.
  if (revealTimer !== undefined) revealActiveTab();
}, { passive: true });
window.addEventListener('resize', scheduleUpdate);
window.addEventListener('wheel', (event) => {
  if (event.deltaY && !tabStrip.contains(event.target)) resumeScrollTracking();
}, { passive: true });
window.addEventListener('touchmove', (event) => {
  if (!tabStrip.contains(event.target)) resumeScrollTracking();
}, { passive: true });
window.addEventListener('keydown', (event) => {
  if (scrollKeys.has(event.key) && !event.defaultPrevented) resumeScrollTracking();
});
window.addEventListener('hashchange', openLinkedAnswer);
openLinkedAnswer();
