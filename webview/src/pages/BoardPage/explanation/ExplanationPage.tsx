import { Suspense, lazy, type ComponentProps } from 'react';

const ChangeExplanationView = lazy(() => import('./ChangeExplanationView').then(module => ({ default: module.ChangeExplanationView })));
const ExplanationView = lazy(() => import('./ExplanationView').then(module => ({ default: module.ExplanationView })));

/** The explanation of a pull request. Its code and its texts are loaded when somebody opens one. */
export function ExplanationPage(props: ComponentProps<typeof ExplanationView>) {
  return <Suspense fallback={null}><ExplanationView {...props} /></Suspense>;
}

/** The explanation of a development without a pull request, loaded the same way. */
export function ChangeExplanationPage(props: ComponentProps<typeof ChangeExplanationView>) {
  return <Suspense fallback={null}><ChangeExplanationView {...props} /></Suspense>;
}
