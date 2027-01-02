// What the sidebar's project checks and the tab's both need.
import { act } from './sidebar-steps.mjs'

export const IN_CONTROL = "You're in control: hand back first."
/** Every `project.run` the page sent, as its op and workspace. */
export const ran = async (page) => (await page.calls()).filter((call) => call.name === 'project.run').map(({ input }) => [input.op, input.workspaceId])
export const slow = (stepMs) => act({ do: 'job', stepMs })
/** A Snapshot with nothing new, which ends the wait of an answered request. */
export const again = act({ do: 'health', like: 'agent-working' })
