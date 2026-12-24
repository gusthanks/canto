i18n = import('i18n')
# --add-location=file: the "#:" references name the file and not the line.
# With line numbers, any code change rewrote every language file and two
# branches collided in all of them.
i18n.gettext(
  'canto',
  args: ['--from-code=UTF-8', '--add-comments', '--add-location=file'],
  preset: 'glib',
)
