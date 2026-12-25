import {useSettings} from '@/contexts/SettingsContext';
import {useClaudeSettings} from '@/contexts/ClaudeSettingsContext';
import {useWorkingDir} from '@/contexts/WorkingDirContext';
import {useTranslation} from '@/i18n';
import {Tabs} from '@/components/Tabs';
import {basename} from '@/pages/ChatPage/ChatInput/basename';

export function ScopeTabs() {
    const {scope, setScope, chatWithoutFolder} = useSettings();
    const {setScope: setClaudeScope} = useClaudeSettings();
    const {workingDirectory} = useWorkingDir();
    // The folder of the chats without a project is no project of the user's.
    const project = chatWithoutFolder ? null : workingDirectory;
    const {t} = useTranslation('settings');

    const handleScopeChange = (newScope: 'global' | 'project') => {
        setScope(newScope);
        setClaudeScope(newScope);
    };

    // A switch (board 2B's "seg"): the scope is a choice between two views of the
    // same page, not two pages, so it reads as one control.
    return (
        <div className="workbench-settings-scope workbench-settings-column">
            <Tabs
                look="segmented"
                label={t('scope.label')}
                value={scope}
                onSelect={handleScopeChange}
                items={[
                    {id: 'global', label: t('scope.global')},
                    {
                        id: 'project',
                        // Named, because the window's project is not on screen while Settings is open.
                        label: project
                            ? <span className="block max-w-[18rem] truncate">{t('scope.projectNamed', {name: basename(project)})}</span>
                            : t('scope.project'),
                        disabled: !project,
                        title: project ?? t('scope.projectDisabledTooltip'),
                    },
                ]}
            />
        </div>
    );
}
