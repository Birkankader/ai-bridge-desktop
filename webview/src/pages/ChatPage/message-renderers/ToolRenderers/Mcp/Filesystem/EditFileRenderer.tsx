import {ToolUseBlockDto} from "@/dto";
import {cn} from "@/utils/cn";
import {useTranslation} from "@/i18n";
import {RendererProps, ToolHeader, ToolWrapper} from "../../common";
import {McpToolBody, McpToolRow} from "../_common";
import { OpenFileName } from '@/pages/ChatPage/message-renderers/ToolRenderers/common/OpenFileName';

class EditFileToolUseDto extends ToolUseBlockDto {
    declare input: {
        path: string;
        edits: Array<{ oldText: string; newText: string }>;
        dryRun?: boolean;
    };
}

export function EditFileRenderer(props: RendererProps) {
    const {t} = useTranslation('chatTools');
    const {toolUse: rawToolUse, toolResult} = props;
    const toolUse = rawToolUse as unknown as EditFileToolUseDto;
    const name = toolUse.name;
    const path = toolUse.input?.path ?? '';
    const fileName = path.split('/').reverse()[0];
    const dryRun = toolUse.input?.dryRun === true;
    const input = toolUse.input ?? {};

    const rawContent = toolResult?.message?.content?.[0];
    const outputText = (rawContent && typeof (rawContent as {content?: unknown}).content === 'string')
        ? (rawContent as {content: string}).content
        : '';

    return (
        <ToolWrapper message={props.message} groupClassName="pb-2.5">
            <ToolHeader name={name}>
                <div className="flex items-center gap-1.5">
                    <OpenFileName path={path}
                        className={cn(
                            "text-text-link text-label font-mono"
                        )}
                    >
                        {fileName}
                    </OpenFileName>
                    {dryRun && (
                        <span className="text-text-secondary text-caption">{t('filesystem.editFile.dryRun')}</span>
                    )}
                </div>
            </ToolHeader>

            <McpToolBody>
                <McpToolRow label={t('filesystem.common.in')}>
                    {JSON.stringify(input, null, 2)}
                </McpToolRow>
                {outputText && (
                    <McpToolRow label={t('filesystem.common.out')}>
                        {outputText}
                    </McpToolRow>
                )}
            </McpToolBody>
        </ToolWrapper>
    );
}
