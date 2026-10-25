import {useTranslation} from "@/i18n";
import {RendererProps, ToolWrapper, toolResultText, toolResultIsError, ResultCaption} from "../../common";
import {CollapsibleBox} from "../_common";
import {JetBrainsToolHeader, JetBrainsResultError, Badge, RawJsonResult, safeParseJson} from "./_shared";

/** A module or dependency entry: a bare name, or an object that names itself. */
interface ListItem {
    name?: string;
    type?: string;
}

/** Pick the result array of `get_project_modules` / `get_project_dependencies`. */
function pickList(parsed: unknown): unknown[] | null {
    if (!parsed || typeof parsed !== 'object') return null;
    const result = parsed as { modules?: unknown; dependencies?: unknown };
    if (Array.isArray(result.modules)) return result.modules;
    if (Array.isArray(result.dependencies)) return result.dependencies;
    const firstArray = Object.values(parsed).find((v) => Array.isArray(v));
    return Array.isArray(firstArray) ? firstArray : null;
}

function itemName(it: unknown): string {
    return typeof it === 'string' ? it : ((it as ListItem | null | undefined)?.name ?? JSON.stringify(it));
}
function itemType(it: unknown): string | undefined {
    return typeof it === 'object' && it ? (it as ListItem).type : undefined;
}

/** `get_project_modules` / `get_project_dependencies`: name (+ type badge) rows. */
export function ProjectListRenderer(props: RendererProps) {
    const {t} = useTranslation('chatTools');
    const out = toolResultText(props.toolResult);
    const isError = toolResultIsError(props.toolResult);
    const list = pickList(safeParseJson(out));

    return (
        <ToolWrapper message={props.message} groupClassName="pb-2.5">
            <JetBrainsToolHeader
                name={props.toolUse.name}
                input={(props.toolUse.input ?? {}) as Record<string, unknown>}
                extra={list ? <span className="text-text-primary/50">{list.length}</span> : undefined}
            />
            {isError ? (
                <JetBrainsResultError toolResult={props.toolResult} />
            ) : !list ? (
                <RawJsonResult out={out} />
            ) : list.length === 0 ? (
                <ResultCaption className="mt-1">{t('jetbrains.projectList.none')}</ResultCaption>
            ) : (
                <div className="mt-1.5">
                    <CollapsibleBox collapsedMaxHeight={200} className="flex flex-col gap-1">
                        {list.map((it, i) => (
                            <div key={i} className="flex items-center gap-2 text-[0.8461rem]">
                                <span className="font-mono text-text-primary/80 truncate">{itemName(it)}</span>
                                {itemType(it) && <Badge>{itemType(it)}</Badge>}
                            </div>
                        ))}
                    </CollapsibleBox>
                </div>
            )}
        </ToolWrapper>
    );
}
