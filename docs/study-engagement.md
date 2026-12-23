# What makes studying in Brilliant and Duolingo engaging?

## What the products do

- **Brilliant gives the learner something to figure out.** Its guided STEM lessons sequence interactive problems from foundational ideas to harder ones and give immediate, answer-specific feedback. A useful unit of interaction is a meaningful prediction or decision followed by an explanation of what happened. [Brilliant's product and instructional design](https://brilliant.org/about/), [Brilliant's interactive problem formats](https://brilliant.org/help/features/).
- **Duolingo makes it easy to start and resume.** Its path gives learners a next lesson and mixes personalized practice into new material. Its exercise selection considers learner knowledge and when previously learned material is due. Bite-sized lessons create reachable stopping points. [Duolingo's path design](https://blog.duolingo.com/new-duolingo-home-screen-design/?lang=en), [Duolingo's exercise selection](https://blog.duolingo.com/how-duolingo-experts-work-with-ai/), [Duolingo's lesson format](https://blog.duolingo.com/duolingo-101-how-to-learn-a-language-on-duolingo/).
- **A small daily commitment can support return.** In Duolingo's own A/B test, letting one lesson count toward the streak independently of the daily goal increased Day 14 app retention by 3.3% relative, while fewer learners met the larger daily goal. The experiment tracked behavior in Duolingo. How much learners retained or could apply remained open. [Duolingo's streak experiment](https://blog.duolingo.com/improving-the-streak/).

## What the learning evidence supports

Roediger and Karpicke found that recalling studied prose improved delayed performance compared with repeated restudy. Karpicke and Blunt also found benefits on questions requiring comprehension and inference from science texts. This supports prompts that ask learners to retrieve or reconstruct an idea before reading the explanation. Carrel can gauge exam transfer with a fresh problem after a delay. [Roediger and Karpicke, 2006](https://journals.sagepub.com/doi/full/10.1111/j.1467-9280.2006.01693.x), [Karpicke and Blunt, 2011](https://www.science.org/doi/10.1126/science.1199327).

## First application in Carrel

1. **Offer one direct next action.** Use the course's existing study state to offer resuming an unfinished lesson, a short review when material is due, or continuing with the next planned lesson as appropriate. Name the activity and its actual scope. Keep the syllabus and practice options available so learners can choose based on their exam priorities. [Carrel's learning loop](design.md), [Duolingo's path design](https://blog.duolingo.com/new-duolingo-home-screen-design/?lang=en).
2. **Ask for a prediction or explanation before revealing the reasoning.** Build on inline quizzes and lesson checks. For a scheduling topic, ask the learner to predict which process runs next under round robin (*tourniquet*) after a timer tick. Once they commit, explain the queue update and give them a chance to try a small variation. Use the existing graded-attempt boundaries for exam answers. [Brilliant's instructional design](https://brilliant.org/about/), [Retrieval practice in science learning](https://www.science.org/doi/10.1126/science.1199327), [Carrel's learning loop](design.md).
3. **Close the session with a clear stopping point.** Show the lesson or review completed and one next action. Use existing FSRS due state to bring concepts back and preserve the time and space learners need for full derivations, code, and TPs. [Duolingo's embedded practice](https://blog.duolingo.com/new-duolingo-home-screen-design/?lang=en), [Carrel's study data and scheduling](formats.md).

Evaluate ease of starting and completion separately from delayed, unaided performance on a fresh exam-style problem. Product behavior suggests hypotheses about engagement. Carrel still needs its own evidence that those changes help learners return and solve course problems.

## Audio

The rewards feature bundles five selectable tracks and four cues in
`web/app/lib/rewards/audio/`. Both music and effects start off. The last track
selection stays on this device. Web Audio loads the selected recording from the
embedded SPA. No external audio service is required.

- [Meditation Impromptu 01](https://incompetech.com/music/royalty-free/index.html?isrc=USUAN1100163) and [Fluidscape](https://incompetech.com/music/royalty-free/index.html?isrc=USUAN1100393) by Kevin MacLeod (incompetech.com), licensed under [Creative Commons Attribution 4.0](https://creativecommons.org/licenses/by/4.0/). The piano recording and a 210-second excerpt of Fluidscape were faded and re-encoded as MP3 for looping.
- [Interface Sounds](https://kenney.nl/assets/interface-sounds) by Kenney, [CC0](https://creativecommons.org/publicdomain/zero/1.0/). The files `pluck_001`, `back_001`, `confirmation_002` and `confirmation_004` from the [WAV mirror](https://github.com/Calinou/kenney-interface-sounds) were converted to mono MP3 for greeting, retry, correct answer and completion.
- White, pink and brown noise loops use 32 seconds of locally generated, level-normalized noise each.
