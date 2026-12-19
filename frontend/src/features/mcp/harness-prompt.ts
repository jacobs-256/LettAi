/**
 * Instructions a person pastes into DeepSeek Harness so that session writes the
 * LettAi stdio server into the current profile. The YAML is the host snippet;
 * the wording must not ask Harness to replace the rest of the patch.
 */
export function harnessSetupPrompt(snippet: string, copy: {
  intro: string
  rules: string
}): string {
  return `${copy.intro.trim()}\n\n${copy.rules.trim()}\n\n\`\`\`yaml\n${snippet.trim()}\n\`\`\``
}
