# A speech model for Turkish

The speech models of [voice control](../226-voice_control/en.md) know a hundred languages, and short Turkish sentences suffer
for it: "Merhaba dünya yaz" could come out as "Malaba duyayas". There is now a model that knows only Turkish. It is less
than a quarter of the size of **Balanced**, answers in a fraction of the time, and hears everyday Turkish better.

## Turn it on

Settings › Voice control › Speech to text lists the speech models under **Where speech is read**, this one first, as
**Turkish**. **Download** gets it, and you can use it right after.
The sound of your voice stays on your computer; what the built-in commands do not know goes to your model as text, as before.

- If you never chose a model and your computer is set up for Turkish, voice control offers this one by itself.
- If you chose **Balanced**, **Quick** or **Best** before, your choice stays. Press **Download** beside **Turkish** to change.
- The composer's microphone uses the same model when your provider profile has no speech-to-text model.

## Names and other languages

The Turkish model knows no other language, and it writes a foreign name the way it sounds: "metirmost" for "Mattermost". So
the app knows how about a hundred and fifty English words that people who make software use sound in a Turkish sentence:
programs such as Mattermost, Outlook, Skype, Chrome, Brave and Unreal Engine, and words such as mail, design, commit, merge,
pull request and deploy. What sounds like one of them is written as it is spelled, with its Turkish ending: "metirmostu aç"
becomes "Mattermost'u aç". The longer names of your own programs are treated the same way. This works in voice control with
every speech model that reads Turkish, takes no time you would notice, and is left out while you dictate.

A word that sounds like a Turkish one is not on the list, so "branş" stays "branş". Names of people are not on it either.

One of the other models listens to the same words again when:

- the Turkish model is not sure of what it heard,
- what it heard is no command: it can be quite sure of "avluk apar" when you said "Outlook'u kapat", or
- what it heard is a command for a program that is not on your computer, also when the command goes on with a text to write.

The app then takes the reading that fits: a command for something that is there wins over one that is not, and a sentence in
English stays English. That second look takes as long as the other model does, about a second with **Balanced**, so such words
are answered later than the rest. While you dictate, words the Turkish model is sure of are taken at once.

The other model is told the names of the programs you have, the well-known ones first, so it listens for "Outlook" and "Excel"
instead of guessing a word that sounds like them. The names stay on your computer.

If you have none of the other models, the download brings **Balanced** along, and the size you see includes it.

## Good to know

- It writes numbers as words: "yirmi üç", not "23".
- It was measured with recorded Turkish voices, without and with noise. Program names inside a Turkish sentence are the part
  it is weakest at.
- Windows only, like the rest of the speech engine on this computer.

The model is [ufakzeka-kulak](https://huggingface.co/ufakai/ufakzeka-kulak) by ufakai, run by
[sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx), both under the Apache 2.0 licence.
