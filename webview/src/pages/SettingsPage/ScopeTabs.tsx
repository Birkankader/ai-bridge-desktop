import {useSettings} from '@/contexts/SettingsContext';
import {useClaudeSettings} from '@/contexts/ClaudeSettingsContext';
import {useWorkingDir} from '@/contexts/WorkingDirContext';
import {useTranslation} from '@/i18n';

export function ScopeTabs() {
    const {scope, setScope} = useSettings();
    const {setScope: setClaudeScope} = useClaudeSettings();
    const {workingDirectory} = useWorkingDir();
    const {t} = useTranslation('settings');

    const handleScopeChange = (newScope: 'global' | 'project') => {
        setScope(newScope);
        setClaudeScope(newScope);
    };

    // A segmented control (board 2B's "seg"): the scope is a choice between two
    // views of the same page, not two pages, so it reads as one control.
    return (
        <div className="workbench-settings-scope workbench-settings-column">
            <div className="workbench-settings-scope-group" role="group" aria-label={t('scope.label')}>
                <button
                    type="button"
                    aria-pressed={scope === 'global'}
                    onClick={() => handleScopeChange('global')}
                    className="transition-colors"
                >
                    {t('scope.global')}
                </button>
                <button
                    type="button"
                    aria-pressed={scope === 'project'}
                    onClick={() => handleScopeChange('project')}
                    disabled={!workingDirectory}
                    className="transition-colors disabled:opacity-40 disabled:cursor-not-allowed"
                    title={!workingDirectory ? t('scope.projectDisabledTooltip') : undefined}
                >
                    {t('scope.project')}
                </button>
            </div>
        </div>
    );
}
