import type { BitbucketExplanation, BitbucketExplanationView, ExplanationPlace } from '@/shared';

/** An explanation as the core sends it, of a made-up change: thumbnails move from one library to another. */

const now: ExplanationPlace = {
  path: 'src/images/thumbnail.py', side: 'new', from: 41, to: 48,
  lines: [
    { n: 41, text: 'def make_thumbnail(source: Path, target: Path, size: int) -> None:' },
    { n: 42, text: '    if size not in SIZES:' },
    { n: 43, text: '        raise ValueError(f"unknown size {size}")' },
    { n: 44, text: '    with Image.open(source) as image:', change: 'added' },
    { n: 45, text: '        image.draft("RGB", (size, size))', change: 'added' },
    { n: 46, text: '        image.thumbnail((size, size))', change: 'added' },
    { n: 47, text: '        image.save(target, "WEBP", quality=82)', change: 'added' },
    { n: 48, text: '' },
  ],
  notes: [
    { line: 44, text: 'The file is opened inside `with`, so it is closed when an error is raised.' },
    { line: 45, text: 'A large JPEG is read at a smaller scale. This is where most of the time is saved.' },
  ],
};
const before: ExplanationPlace = {
  path: 'src/images/thumbnail.py', side: 'old', from: 38, to: 40,
  lines: [
    { n: 38, text: '    command = ["magick", str(source), "-thumbnail", f"{size}x{size}", str(target)]', change: 'removed' },
    { n: 39, text: '    result = subprocess.run(command, capture_output=True)', change: 'removed' },
    { n: 40, text: '    return result.returncode == 0', change: 'removed' },
  ],
  notes: [{ line: 40, text: 'A failure became `False`, and nobody looked at it.' }],
};

export const EXPLANATION: BitbucketExplanation = {
  key: 'ACME/files/7',
  title: 'Make thumbnails in the process',
  author: 'Deniz Example',
  from: 'feature/thumbnails',
  to: 'main',
  commit: 'a1b2c3d4e5f60718293a4b5c6d7e8f9012345678',
  explainedAt: '2026-12-28T08:00:00Z',
  durationMs: 214_000,
  language: 'English',
  source: 'agent',
  leftOut: 1,
  parts: {
    overview: {
      headline: 'Thumbnails are made in the process, not by a program started for each picture',
      summary: 'When a picture is uploaded, the service makes two smaller copies of it. It used to start `magick` once for each copy. Now the **Pillow** library does it inside the worker.',
      why: 'Starting a program for each picture took longer than resizing it, and a failure was never noticed.',
      whySource: 'description',
      changes: [
        { topic: 'How a picture is resized', before: 'A `magick` process per size, its exit code turned into `True` or `False`.', after: '`Image.thumbnail` in the worker. An error is raised and the job is tried again.', code: [now] },
        { topic: 'The format', after: 'Thumbnails are WebP.' },
      ],
      files: [
        { path: 'src/images/thumbnail.py', kind: 'changed', added: 24, removed: 31, role: 'Makes one thumbnail' },
        { path: 'src/images/magick.py', kind: 'deleted', added: 0, removed: 58, role: 'Started the program' },
        { path: 'tests/test_thumbnail.py', kind: 'new', added: 40, removed: 0 },
      ],
      flows: [
        { name: 'A picture is uploaded', about: 'From the request to the two saved copies' },
        { name: 'A picture cannot be read', about: 'What happens to a broken file' },
      ],
      unsure: ['Whether old PNG thumbnails are removed: nothing in the change does it.'],
    },
    concepts: {
      concepts: [
        { term: 'Thumbnail', simple: 'A small copy of a picture, shown in lists.', here: 'Two are made for each upload: 160 and 640 pixels.', kind: 'domain' },
        { term: 'Draft mode', simple: 'Reading a JPEG at a half, a quarter or an eighth of its size.', detail: 'The JPEG format stores blocks of 8 by 8, so a reader can skip detail it will not need.', kind: 'technology', code: [now] },
      ],
    },
    flows: {
      flows: [
        {
          name: 'A picture is uploaded', goal: 'Two smaller copies stand beside the picture before the list is drawn.',
          starts: '`POST /files`', input: 'The path of the saved picture', output: 'Two `.webp` files',
          steps: [
            { title: 'The upload is saved', text: 'The request handler writes the file and puts a job in the queue.', kind: 'start' },
            { title: 'The size is checked', text: 'Only the sizes in `SIZES` are allowed.', kind: 'decision', code: [now] },
            {
              title: 'The picture is resized', text: 'Pillow reads the picture and writes the copy.', kind: 'process', code: [now],
              before: { text: 'A `magick` process did both.', code: [before] },
            },
            { title: 'The list is told', text: 'The row gets the new address.', kind: 'end' },
          ],
        },
        { name: 'A picture cannot be read', steps: [{ title: 'The error is raised', text: 'The job fails and is tried twice more.', kind: 'process' }] },
      ],
    },
    decisions: {
      decisions: [{ title: 'Resize inside the worker', choice: 'Pillow in the same process', reason: 'No process start for each picture.', reasonSource: 'code', alternative: 'One long-running `magick` process', cost: 'A picture that needs much memory now uses the worker\'s.' }],
      risks: [
        { title: 'A very large picture', text: 'It can use all the memory of the worker.', handled: '`Image.MAX_IMAGE_PIXELS` refuses it.' },
        { title: 'Old thumbnails', text: 'The PNG copies stay on the disk.' },
      ],
      questions: [{ question: 'What happens when the same picture is uploaded twice?', answer: 'The second copy replaces the first.' }],
    },
    quiz: {
      questions: [
        { type: 'choice', question: 'Why is a failure noticed now?', options: [
          { text: 'An error is raised in the worker', right: true, why: 'The queue tries the job again.' },
          { text: 'The exit code is checked', right: false, why: 'There is no process any more.' },
          { text: 'A log is read every hour', right: false },
        ] },
        { type: 'open', question: 'Where does the time go that is saved?', expected: 'No program is started, and large JPEG files are read at a smaller scale.' },
      ],
      tasks: [{ title: 'Add a third size', text: 'Find every place that has to know of it.', answer: '`SIZES` and the list\'s `srcset`.' }],
    },
  },
  questions: [{ id: 'q1', question: 'Is the old file removed?', answer: 'No. Nothing in the change does it.', place: 'flow › A picture is uploaded › step 3: The picture is resized' }],
};

export const DONE: BitbucketExplanationView = { key: EXPLANATION.key, state: 'done', explanation: EXPLANATION };

/** While it is written: the overview and the first flow are there. */
export const WRITING: BitbucketExplanationView = {
  key: EXPLANATION.key,
  state: 'explaining',
  since: '2026-12-28T08:00:00Z',
  step: 'flows',
  stepSince: '2026-12-28T08:01:30Z',
  wanted: ['overview', 'concepts', 'flows', 'decisions', 'quiz'],
  source: 'agent',
  flows: { done: 1, total: 2 },
  explanation: {
    ...EXPLANATION,
    explainedAt: undefined,
    parts: {
      overview: EXPLANATION.parts.overview,
      concepts: EXPLANATION.parts.concepts,
      flows: { flows: EXPLANATION.parts.flows!.flows.slice(0, 1) },
    },
  },
};
