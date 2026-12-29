// GENERATED CODE - DO NOT MODIFY BY HAND
// coverage:ignore-file
// ignore_for_file: type=lint, type=warning, deprecated_member_use, deprecated_member_use_from_same_package
// ignore_for_file: unused_element, deprecated_member_use, deprecated_member_use_from_same_package, use_function_type_syntax_for_parameters, unnecessary_const, avoid_init_to_null, invalid_override_different_default_values_named, prefer_expression_function_bodies, annotate_overrides, invalid_annotation_target, unnecessary_question_mark

part of 'rows.dart';

// **************************************************************************
// FreezedGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// dart format off
T _$identity<T>(T value) => value;
/// @nodoc
mixin _$Burn {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is Burn);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'Burn()';
}


}

/// @nodoc
class $BurnCopyWith<$Res>  {
$BurnCopyWith(Burn _, $Res Function(Burn) __);
}


/// Adds pattern-matching-related methods to [Burn].
extension BurnPatterns on Burn {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( Burn_Concealed value)?  concealed,TResult Function( Burn_Revealed value)?  revealed,TResult Function( Burn_Mine value)?  mine,required TResult orElse(),}){
final _that = this;
switch (_that) {
case Burn_Concealed() when concealed != null:
return concealed(_that);case Burn_Revealed() when revealed != null:
return revealed(_that);case Burn_Mine() when mine != null:
return mine(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( Burn_Concealed value)  concealed,required TResult Function( Burn_Revealed value)  revealed,required TResult Function( Burn_Mine value)  mine,}){
final _that = this;
switch (_that) {
case Burn_Concealed():
return concealed(_that);case Burn_Revealed():
return revealed(_that);case Burn_Mine():
return mine(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( Burn_Concealed value)?  concealed,TResult? Function( Burn_Revealed value)?  revealed,TResult? Function( Burn_Mine value)?  mine,}){
final _that = this;
switch (_that) {
case Burn_Concealed() when concealed != null:
return concealed(_that);case Burn_Revealed() when revealed != null:
return revealed(_that);case Burn_Mine() when mine != null:
return mine(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  concealed,TResult Function( PlatformInt64 expireAt)?  revealed,TResult Function()?  mine,required TResult orElse(),}) {final _that = this;
switch (_that) {
case Burn_Concealed() when concealed != null:
return concealed();case Burn_Revealed() when revealed != null:
return revealed(_that.expireAt);case Burn_Mine() when mine != null:
return mine();case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  concealed,required TResult Function( PlatformInt64 expireAt)  revealed,required TResult Function()  mine,}) {final _that = this;
switch (_that) {
case Burn_Concealed():
return concealed();case Burn_Revealed():
return revealed(_that.expireAt);case Burn_Mine():
return mine();}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  concealed,TResult? Function( PlatformInt64 expireAt)?  revealed,TResult? Function()?  mine,}) {final _that = this;
switch (_that) {
case Burn_Concealed() when concealed != null:
return concealed();case Burn_Revealed() when revealed != null:
return revealed(_that.expireAt);case Burn_Mine() when mine != null:
return mine();case _:
  return null;

}
}

}

/// @nodoc


class Burn_Concealed extends Burn {
  const Burn_Concealed(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is Burn_Concealed);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'Burn.concealed()';
}


}




/// @nodoc


class Burn_Revealed extends Burn {
  const Burn_Revealed({required this.expireAt}): super._();
  

/// When it goes, in milliseconds since 1970.
 final  PlatformInt64 expireAt;

/// Create a copy of Burn
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$Burn_RevealedCopyWith<Burn_Revealed> get copyWith => _$Burn_RevealedCopyWithImpl<Burn_Revealed>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is Burn_Revealed&&(identical(other.expireAt, expireAt) || other.expireAt == expireAt));
}


@override
int get hashCode {
    return Object.hash(runtimeType,expireAt);
}

@override
String toString() {
    return 'Burn.revealed(expireAt: $expireAt)';
}


}

/// @nodoc
abstract mixin class $Burn_RevealedCopyWith<$Res> implements $BurnCopyWith<$Res> {
  factory $Burn_RevealedCopyWith(Burn_Revealed value, $Res Function(Burn_Revealed) _then) = _$Burn_RevealedCopyWithImpl;
@useResult
$Res call({
 PlatformInt64 expireAt
});




}
/// @nodoc
class _$Burn_RevealedCopyWithImpl<$Res>
    implements $Burn_RevealedCopyWith<$Res> {
  _$Burn_RevealedCopyWithImpl(this._self, this._then);

  final Burn_Revealed _self;
  final $Res Function(Burn_Revealed) _then;

/// Create a copy of Burn
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? expireAt = null,}) {
  return _then(Burn_Revealed(
expireAt: null == expireAt ? _self.expireAt : expireAt // ignore: cast_nullable_to_non_nullable
as PlatformInt64,
  ));
}


}

/// @nodoc


class Burn_Mine extends Burn {
  const Burn_Mine(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is Burn_Mine);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'Burn.mine()';
}


}




/// @nodoc
mixin _$CoreEvent {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'CoreEvent()';
}


}

/// @nodoc
class $CoreEventCopyWith<$Res>  {
$CoreEventCopyWith(CoreEvent _, $Res Function(CoreEvent) __);
}


/// Adds pattern-matching-related methods to [CoreEvent].
extension CoreEventPatterns on CoreEvent {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( CoreEvent_Notice value)?  notice,TResult Function( CoreEvent_About value)?  about,TResult Function( CoreEvent_Pinned value)?  pinned,TResult Function( CoreEvent_Versions value)?  versions,TResult Function( CoreEvent_Files value)?  files,TResult Function( CoreEvent_Devices value)?  devices,TResult Function( CoreEvent_PasswordChanged value)?  passwordChanged,TResult Function( CoreEvent_Deactivated value)?  deactivated,TResult Function( CoreEvent_NotDeactivated value)?  notDeactivated,TResult Function( CoreEvent_MfaKey value)?  mfaKey,TResult Function( CoreEvent_MfaChanged value)?  mfaChanged,TResult Function( CoreEvent_Tokens value)?  tokens,TResult Function( CoreEvent_Apps value)?  apps,TResult Function( CoreEvent_Me value)?  me,TResult Function( CoreEvent_Home value)?  home,TResult Function( CoreEvent_Connection value)?  connection,TResult Function( CoreEvent_SignedOut value)?  signedOut,TResult Function( CoreEvent_Channel value)?  channel,TResult Function( CoreEvent_NotLoaded value)?  notLoaded,TResult Function( CoreEvent_NotShown value)?  notShown,TResult Function( CoreEvent_InThread value)?  inThread,TResult Function( CoreEvent_Linked value)?  linked,TResult Function( CoreEvent_ActionDone value)?  actionDone,TResult Function( CoreEvent_Form value)?  form,TResult Function( CoreEvent_FormAnswered value)?  formAnswered,TResult Function( CoreEvent_FormChoices value)?  formChoices,TResult Function( CoreEvent_Commands value)?  commands,TResult Function( CoreEvent_Suggestions value)?  suggestions,TResult Function( CoreEvent_Gifs value)?  gifs,TResult Function( CoreEvent_CommandRan value)?  commandRan,TResult Function( CoreEvent_Found value)?  found,TResult Function( CoreEvent_Saved value)?  saved,TResult Function( CoreEvent_Thread value)?  thread,TResult Function( CoreEvent_Activity value)?  activity,TResult Function( CoreEvent_Drafts value)?  drafts,TResult Function( CoreEvent_Scheduled value)?  scheduled,TResult Function( CoreEvent_NotScheduled value)?  notScheduled,TResult Function( CoreEvent_People value)?  people,TResult Function( CoreEvent_Directory value)?  directory,TResult Function( CoreEvent_Members value)?  members,TResult Function( CoreEvent_Addable value)?  addable,TResult Function( CoreEvent_Groups value)?  groups,TResult Function( CoreEvent_Integrations value)?  integrations,TResult Function( CoreEvent_IntegrationNotChanged value)?  integrationNotChanged,TResult Function( CoreEvent_JoinableTeams value)?  joinableTeams,TResult Function( CoreEvent_TeamAbout value)?  teamAbout,TResult Function( CoreEvent_TeamJoined value)?  teamJoined,TResult Function( CoreEvent_Invitable value)?  invitable,TResult Function( CoreEvent_Invited value)?  invited,TResult Function( CoreEvent_Opened value)?  opened,TResult Function( CoreEvent_Typing value)?  typing,TResult Function( CoreEvent_Failed value)?  failed,TResult Function( CoreEvent_Avatar value)?  avatar,TResult Function( CoreEvent_TeamIcon value)?  teamIcon,TResult Function( CoreEvent_CustomEmoji value)?  customEmoji,TResult Function( CoreEvent_DateFound value)?  dateFound,TResult Function( CoreEvent_CommonTeams value)?  commonTeams,TResult Function( CoreEvent_Moved value)?  moved,TResult Function( CoreEvent_PublicLink value)?  publicLink,TResult Function( CoreEvent_Details value)?  details,TResult Function( CoreEvent_OwnDetails value)?  ownDetails,TResult Function( CoreEvent_Terms value)?  terms,TResult Function( CoreEvent_Chosen value)?  chosen,TResult Function( CoreEvent_OwnEmoji value)?  ownEmoji,TResult Function( CoreEvent_Image value)?  image,TResult Function( CoreEvent_Upload value)?  upload,TResult Function( CoreEvent_Download value)?  download,required TResult orElse(),}){
final _that = this;
switch (_that) {
case CoreEvent_Notice() when notice != null:
return notice(_that);case CoreEvent_About() when about != null:
return about(_that);case CoreEvent_Pinned() when pinned != null:
return pinned(_that);case CoreEvent_Versions() when versions != null:
return versions(_that);case CoreEvent_Files() when files != null:
return files(_that);case CoreEvent_Devices() when devices != null:
return devices(_that);case CoreEvent_PasswordChanged() when passwordChanged != null:
return passwordChanged(_that);case CoreEvent_Deactivated() when deactivated != null:
return deactivated(_that);case CoreEvent_NotDeactivated() when notDeactivated != null:
return notDeactivated(_that);case CoreEvent_MfaKey() when mfaKey != null:
return mfaKey(_that);case CoreEvent_MfaChanged() when mfaChanged != null:
return mfaChanged(_that);case CoreEvent_Tokens() when tokens != null:
return tokens(_that);case CoreEvent_Apps() when apps != null:
return apps(_that);case CoreEvent_Me() when me != null:
return me(_that);case CoreEvent_Home() when home != null:
return home(_that);case CoreEvent_Connection() when connection != null:
return connection(_that);case CoreEvent_SignedOut() when signedOut != null:
return signedOut(_that);case CoreEvent_Channel() when channel != null:
return channel(_that);case CoreEvent_NotLoaded() when notLoaded != null:
return notLoaded(_that);case CoreEvent_NotShown() when notShown != null:
return notShown(_that);case CoreEvent_InThread() when inThread != null:
return inThread(_that);case CoreEvent_Linked() when linked != null:
return linked(_that);case CoreEvent_ActionDone() when actionDone != null:
return actionDone(_that);case CoreEvent_Form() when form != null:
return form(_that);case CoreEvent_FormAnswered() when formAnswered != null:
return formAnswered(_that);case CoreEvent_FormChoices() when formChoices != null:
return formChoices(_that);case CoreEvent_Commands() when commands != null:
return commands(_that);case CoreEvent_Suggestions() when suggestions != null:
return suggestions(_that);case CoreEvent_Gifs() when gifs != null:
return gifs(_that);case CoreEvent_CommandRan() when commandRan != null:
return commandRan(_that);case CoreEvent_Found() when found != null:
return found(_that);case CoreEvent_Saved() when saved != null:
return saved(_that);case CoreEvent_Thread() when thread != null:
return thread(_that);case CoreEvent_Activity() when activity != null:
return activity(_that);case CoreEvent_Drafts() when drafts != null:
return drafts(_that);case CoreEvent_Scheduled() when scheduled != null:
return scheduled(_that);case CoreEvent_NotScheduled() when notScheduled != null:
return notScheduled(_that);case CoreEvent_People() when people != null:
return people(_that);case CoreEvent_Directory() when directory != null:
return directory(_that);case CoreEvent_Members() when members != null:
return members(_that);case CoreEvent_Addable() when addable != null:
return addable(_that);case CoreEvent_Groups() when groups != null:
return groups(_that);case CoreEvent_Integrations() when integrations != null:
return integrations(_that);case CoreEvent_IntegrationNotChanged() when integrationNotChanged != null:
return integrationNotChanged(_that);case CoreEvent_JoinableTeams() when joinableTeams != null:
return joinableTeams(_that);case CoreEvent_TeamAbout() when teamAbout != null:
return teamAbout(_that);case CoreEvent_TeamJoined() when teamJoined != null:
return teamJoined(_that);case CoreEvent_Invitable() when invitable != null:
return invitable(_that);case CoreEvent_Invited() when invited != null:
return invited(_that);case CoreEvent_Opened() when opened != null:
return opened(_that);case CoreEvent_Typing() when typing != null:
return typing(_that);case CoreEvent_Failed() when failed != null:
return failed(_that);case CoreEvent_Avatar() when avatar != null:
return avatar(_that);case CoreEvent_TeamIcon() when teamIcon != null:
return teamIcon(_that);case CoreEvent_CustomEmoji() when customEmoji != null:
return customEmoji(_that);case CoreEvent_DateFound() when dateFound != null:
return dateFound(_that);case CoreEvent_CommonTeams() when commonTeams != null:
return commonTeams(_that);case CoreEvent_Moved() when moved != null:
return moved(_that);case CoreEvent_PublicLink() when publicLink != null:
return publicLink(_that);case CoreEvent_Details() when details != null:
return details(_that);case CoreEvent_OwnDetails() when ownDetails != null:
return ownDetails(_that);case CoreEvent_Terms() when terms != null:
return terms(_that);case CoreEvent_Chosen() when chosen != null:
return chosen(_that);case CoreEvent_OwnEmoji() when ownEmoji != null:
return ownEmoji(_that);case CoreEvent_Image() when image != null:
return image(_that);case CoreEvent_Upload() when upload != null:
return upload(_that);case CoreEvent_Download() when download != null:
return download(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( CoreEvent_Notice value)  notice,required TResult Function( CoreEvent_About value)  about,required TResult Function( CoreEvent_Pinned value)  pinned,required TResult Function( CoreEvent_Versions value)  versions,required TResult Function( CoreEvent_Files value)  files,required TResult Function( CoreEvent_Devices value)  devices,required TResult Function( CoreEvent_PasswordChanged value)  passwordChanged,required TResult Function( CoreEvent_Deactivated value)  deactivated,required TResult Function( CoreEvent_NotDeactivated value)  notDeactivated,required TResult Function( CoreEvent_MfaKey value)  mfaKey,required TResult Function( CoreEvent_MfaChanged value)  mfaChanged,required TResult Function( CoreEvent_Tokens value)  tokens,required TResult Function( CoreEvent_Apps value)  apps,required TResult Function( CoreEvent_Me value)  me,required TResult Function( CoreEvent_Home value)  home,required TResult Function( CoreEvent_Connection value)  connection,required TResult Function( CoreEvent_SignedOut value)  signedOut,required TResult Function( CoreEvent_Channel value)  channel,required TResult Function( CoreEvent_NotLoaded value)  notLoaded,required TResult Function( CoreEvent_NotShown value)  notShown,required TResult Function( CoreEvent_InThread value)  inThread,required TResult Function( CoreEvent_Linked value)  linked,required TResult Function( CoreEvent_ActionDone value)  actionDone,required TResult Function( CoreEvent_Form value)  form,required TResult Function( CoreEvent_FormAnswered value)  formAnswered,required TResult Function( CoreEvent_FormChoices value)  formChoices,required TResult Function( CoreEvent_Commands value)  commands,required TResult Function( CoreEvent_Suggestions value)  suggestions,required TResult Function( CoreEvent_Gifs value)  gifs,required TResult Function( CoreEvent_CommandRan value)  commandRan,required TResult Function( CoreEvent_Found value)  found,required TResult Function( CoreEvent_Saved value)  saved,required TResult Function( CoreEvent_Thread value)  thread,required TResult Function( CoreEvent_Activity value)  activity,required TResult Function( CoreEvent_Drafts value)  drafts,required TResult Function( CoreEvent_Scheduled value)  scheduled,required TResult Function( CoreEvent_NotScheduled value)  notScheduled,required TResult Function( CoreEvent_People value)  people,required TResult Function( CoreEvent_Directory value)  directory,required TResult Function( CoreEvent_Members value)  members,required TResult Function( CoreEvent_Addable value)  addable,required TResult Function( CoreEvent_Groups value)  groups,required TResult Function( CoreEvent_Integrations value)  integrations,required TResult Function( CoreEvent_IntegrationNotChanged value)  integrationNotChanged,required TResult Function( CoreEvent_JoinableTeams value)  joinableTeams,required TResult Function( CoreEvent_TeamAbout value)  teamAbout,required TResult Function( CoreEvent_TeamJoined value)  teamJoined,required TResult Function( CoreEvent_Invitable value)  invitable,required TResult Function( CoreEvent_Invited value)  invited,required TResult Function( CoreEvent_Opened value)  opened,required TResult Function( CoreEvent_Typing value)  typing,required TResult Function( CoreEvent_Failed value)  failed,required TResult Function( CoreEvent_Avatar value)  avatar,required TResult Function( CoreEvent_TeamIcon value)  teamIcon,required TResult Function( CoreEvent_CustomEmoji value)  customEmoji,required TResult Function( CoreEvent_DateFound value)  dateFound,required TResult Function( CoreEvent_CommonTeams value)  commonTeams,required TResult Function( CoreEvent_Moved value)  moved,required TResult Function( CoreEvent_PublicLink value)  publicLink,required TResult Function( CoreEvent_Details value)  details,required TResult Function( CoreEvent_OwnDetails value)  ownDetails,required TResult Function( CoreEvent_Terms value)  terms,required TResult Function( CoreEvent_Chosen value)  chosen,required TResult Function( CoreEvent_OwnEmoji value)  ownEmoji,required TResult Function( CoreEvent_Image value)  image,required TResult Function( CoreEvent_Upload value)  upload,required TResult Function( CoreEvent_Download value)  download,}){
final _that = this;
switch (_that) {
case CoreEvent_Notice():
return notice(_that);case CoreEvent_About():
return about(_that);case CoreEvent_Pinned():
return pinned(_that);case CoreEvent_Versions():
return versions(_that);case CoreEvent_Files():
return files(_that);case CoreEvent_Devices():
return devices(_that);case CoreEvent_PasswordChanged():
return passwordChanged(_that);case CoreEvent_Deactivated():
return deactivated(_that);case CoreEvent_NotDeactivated():
return notDeactivated(_that);case CoreEvent_MfaKey():
return mfaKey(_that);case CoreEvent_MfaChanged():
return mfaChanged(_that);case CoreEvent_Tokens():
return tokens(_that);case CoreEvent_Apps():
return apps(_that);case CoreEvent_Me():
return me(_that);case CoreEvent_Home():
return home(_that);case CoreEvent_Connection():
return connection(_that);case CoreEvent_SignedOut():
return signedOut(_that);case CoreEvent_Channel():
return channel(_that);case CoreEvent_NotLoaded():
return notLoaded(_that);case CoreEvent_NotShown():
return notShown(_that);case CoreEvent_InThread():
return inThread(_that);case CoreEvent_Linked():
return linked(_that);case CoreEvent_ActionDone():
return actionDone(_that);case CoreEvent_Form():
return form(_that);case CoreEvent_FormAnswered():
return formAnswered(_that);case CoreEvent_FormChoices():
return formChoices(_that);case CoreEvent_Commands():
return commands(_that);case CoreEvent_Suggestions():
return suggestions(_that);case CoreEvent_Gifs():
return gifs(_that);case CoreEvent_CommandRan():
return commandRan(_that);case CoreEvent_Found():
return found(_that);case CoreEvent_Saved():
return saved(_that);case CoreEvent_Thread():
return thread(_that);case CoreEvent_Activity():
return activity(_that);case CoreEvent_Drafts():
return drafts(_that);case CoreEvent_Scheduled():
return scheduled(_that);case CoreEvent_NotScheduled():
return notScheduled(_that);case CoreEvent_People():
return people(_that);case CoreEvent_Directory():
return directory(_that);case CoreEvent_Members():
return members(_that);case CoreEvent_Addable():
return addable(_that);case CoreEvent_Groups():
return groups(_that);case CoreEvent_Integrations():
return integrations(_that);case CoreEvent_IntegrationNotChanged():
return integrationNotChanged(_that);case CoreEvent_JoinableTeams():
return joinableTeams(_that);case CoreEvent_TeamAbout():
return teamAbout(_that);case CoreEvent_TeamJoined():
return teamJoined(_that);case CoreEvent_Invitable():
return invitable(_that);case CoreEvent_Invited():
return invited(_that);case CoreEvent_Opened():
return opened(_that);case CoreEvent_Typing():
return typing(_that);case CoreEvent_Failed():
return failed(_that);case CoreEvent_Avatar():
return avatar(_that);case CoreEvent_TeamIcon():
return teamIcon(_that);case CoreEvent_CustomEmoji():
return customEmoji(_that);case CoreEvent_DateFound():
return dateFound(_that);case CoreEvent_CommonTeams():
return commonTeams(_that);case CoreEvent_Moved():
return moved(_that);case CoreEvent_PublicLink():
return publicLink(_that);case CoreEvent_Details():
return details(_that);case CoreEvent_OwnDetails():
return ownDetails(_that);case CoreEvent_Terms():
return terms(_that);case CoreEvent_Chosen():
return chosen(_that);case CoreEvent_OwnEmoji():
return ownEmoji(_that);case CoreEvent_Image():
return image(_that);case CoreEvent_Upload():
return upload(_that);case CoreEvent_Download():
return download(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( CoreEvent_Notice value)?  notice,TResult? Function( CoreEvent_About value)?  about,TResult? Function( CoreEvent_Pinned value)?  pinned,TResult? Function( CoreEvent_Versions value)?  versions,TResult? Function( CoreEvent_Files value)?  files,TResult? Function( CoreEvent_Devices value)?  devices,TResult? Function( CoreEvent_PasswordChanged value)?  passwordChanged,TResult? Function( CoreEvent_Deactivated value)?  deactivated,TResult? Function( CoreEvent_NotDeactivated value)?  notDeactivated,TResult? Function( CoreEvent_MfaKey value)?  mfaKey,TResult? Function( CoreEvent_MfaChanged value)?  mfaChanged,TResult? Function( CoreEvent_Tokens value)?  tokens,TResult? Function( CoreEvent_Apps value)?  apps,TResult? Function( CoreEvent_Me value)?  me,TResult? Function( CoreEvent_Home value)?  home,TResult? Function( CoreEvent_Connection value)?  connection,TResult? Function( CoreEvent_SignedOut value)?  signedOut,TResult? Function( CoreEvent_Channel value)?  channel,TResult? Function( CoreEvent_NotLoaded value)?  notLoaded,TResult? Function( CoreEvent_NotShown value)?  notShown,TResult? Function( CoreEvent_InThread value)?  inThread,TResult? Function( CoreEvent_Linked value)?  linked,TResult? Function( CoreEvent_ActionDone value)?  actionDone,TResult? Function( CoreEvent_Form value)?  form,TResult? Function( CoreEvent_FormAnswered value)?  formAnswered,TResult? Function( CoreEvent_FormChoices value)?  formChoices,TResult? Function( CoreEvent_Commands value)?  commands,TResult? Function( CoreEvent_Suggestions value)?  suggestions,TResult? Function( CoreEvent_Gifs value)?  gifs,TResult? Function( CoreEvent_CommandRan value)?  commandRan,TResult? Function( CoreEvent_Found value)?  found,TResult? Function( CoreEvent_Saved value)?  saved,TResult? Function( CoreEvent_Thread value)?  thread,TResult? Function( CoreEvent_Activity value)?  activity,TResult? Function( CoreEvent_Drafts value)?  drafts,TResult? Function( CoreEvent_Scheduled value)?  scheduled,TResult? Function( CoreEvent_NotScheduled value)?  notScheduled,TResult? Function( CoreEvent_People value)?  people,TResult? Function( CoreEvent_Directory value)?  directory,TResult? Function( CoreEvent_Members value)?  members,TResult? Function( CoreEvent_Addable value)?  addable,TResult? Function( CoreEvent_Groups value)?  groups,TResult? Function( CoreEvent_Integrations value)?  integrations,TResult? Function( CoreEvent_IntegrationNotChanged value)?  integrationNotChanged,TResult? Function( CoreEvent_JoinableTeams value)?  joinableTeams,TResult? Function( CoreEvent_TeamAbout value)?  teamAbout,TResult? Function( CoreEvent_TeamJoined value)?  teamJoined,TResult? Function( CoreEvent_Invitable value)?  invitable,TResult? Function( CoreEvent_Invited value)?  invited,TResult? Function( CoreEvent_Opened value)?  opened,TResult? Function( CoreEvent_Typing value)?  typing,TResult? Function( CoreEvent_Failed value)?  failed,TResult? Function( CoreEvent_Avatar value)?  avatar,TResult? Function( CoreEvent_TeamIcon value)?  teamIcon,TResult? Function( CoreEvent_CustomEmoji value)?  customEmoji,TResult? Function( CoreEvent_DateFound value)?  dateFound,TResult? Function( CoreEvent_CommonTeams value)?  commonTeams,TResult? Function( CoreEvent_Moved value)?  moved,TResult? Function( CoreEvent_PublicLink value)?  publicLink,TResult? Function( CoreEvent_Details value)?  details,TResult? Function( CoreEvent_OwnDetails value)?  ownDetails,TResult? Function( CoreEvent_Terms value)?  terms,TResult? Function( CoreEvent_Chosen value)?  chosen,TResult? Function( CoreEvent_OwnEmoji value)?  ownEmoji,TResult? Function( CoreEvent_Image value)?  image,TResult? Function( CoreEvent_Upload value)?  upload,TResult? Function( CoreEvent_Download value)?  download,}){
final _that = this;
switch (_that) {
case CoreEvent_Notice() when notice != null:
return notice(_that);case CoreEvent_About() when about != null:
return about(_that);case CoreEvent_Pinned() when pinned != null:
return pinned(_that);case CoreEvent_Versions() when versions != null:
return versions(_that);case CoreEvent_Files() when files != null:
return files(_that);case CoreEvent_Devices() when devices != null:
return devices(_that);case CoreEvent_PasswordChanged() when passwordChanged != null:
return passwordChanged(_that);case CoreEvent_Deactivated() when deactivated != null:
return deactivated(_that);case CoreEvent_NotDeactivated() when notDeactivated != null:
return notDeactivated(_that);case CoreEvent_MfaKey() when mfaKey != null:
return mfaKey(_that);case CoreEvent_MfaChanged() when mfaChanged != null:
return mfaChanged(_that);case CoreEvent_Tokens() when tokens != null:
return tokens(_that);case CoreEvent_Apps() when apps != null:
return apps(_that);case CoreEvent_Me() when me != null:
return me(_that);case CoreEvent_Home() when home != null:
return home(_that);case CoreEvent_Connection() when connection != null:
return connection(_that);case CoreEvent_SignedOut() when signedOut != null:
return signedOut(_that);case CoreEvent_Channel() when channel != null:
return channel(_that);case CoreEvent_NotLoaded() when notLoaded != null:
return notLoaded(_that);case CoreEvent_NotShown() when notShown != null:
return notShown(_that);case CoreEvent_InThread() when inThread != null:
return inThread(_that);case CoreEvent_Linked() when linked != null:
return linked(_that);case CoreEvent_ActionDone() when actionDone != null:
return actionDone(_that);case CoreEvent_Form() when form != null:
return form(_that);case CoreEvent_FormAnswered() when formAnswered != null:
return formAnswered(_that);case CoreEvent_FormChoices() when formChoices != null:
return formChoices(_that);case CoreEvent_Commands() when commands != null:
return commands(_that);case CoreEvent_Suggestions() when suggestions != null:
return suggestions(_that);case CoreEvent_Gifs() when gifs != null:
return gifs(_that);case CoreEvent_CommandRan() when commandRan != null:
return commandRan(_that);case CoreEvent_Found() when found != null:
return found(_that);case CoreEvent_Saved() when saved != null:
return saved(_that);case CoreEvent_Thread() when thread != null:
return thread(_that);case CoreEvent_Activity() when activity != null:
return activity(_that);case CoreEvent_Drafts() when drafts != null:
return drafts(_that);case CoreEvent_Scheduled() when scheduled != null:
return scheduled(_that);case CoreEvent_NotScheduled() when notScheduled != null:
return notScheduled(_that);case CoreEvent_People() when people != null:
return people(_that);case CoreEvent_Directory() when directory != null:
return directory(_that);case CoreEvent_Members() when members != null:
return members(_that);case CoreEvent_Addable() when addable != null:
return addable(_that);case CoreEvent_Groups() when groups != null:
return groups(_that);case CoreEvent_Integrations() when integrations != null:
return integrations(_that);case CoreEvent_IntegrationNotChanged() when integrationNotChanged != null:
return integrationNotChanged(_that);case CoreEvent_JoinableTeams() when joinableTeams != null:
return joinableTeams(_that);case CoreEvent_TeamAbout() when teamAbout != null:
return teamAbout(_that);case CoreEvent_TeamJoined() when teamJoined != null:
return teamJoined(_that);case CoreEvent_Invitable() when invitable != null:
return invitable(_that);case CoreEvent_Invited() when invited != null:
return invited(_that);case CoreEvent_Opened() when opened != null:
return opened(_that);case CoreEvent_Typing() when typing != null:
return typing(_that);case CoreEvent_Failed() when failed != null:
return failed(_that);case CoreEvent_Avatar() when avatar != null:
return avatar(_that);case CoreEvent_TeamIcon() when teamIcon != null:
return teamIcon(_that);case CoreEvent_CustomEmoji() when customEmoji != null:
return customEmoji(_that);case CoreEvent_DateFound() when dateFound != null:
return dateFound(_that);case CoreEvent_CommonTeams() when commonTeams != null:
return commonTeams(_that);case CoreEvent_Moved() when moved != null:
return moved(_that);case CoreEvent_PublicLink() when publicLink != null:
return publicLink(_that);case CoreEvent_Details() when details != null:
return details(_that);case CoreEvent_OwnDetails() when ownDetails != null:
return ownDetails(_that);case CoreEvent_Terms() when terms != null:
return terms(_that);case CoreEvent_Chosen() when chosen != null:
return chosen(_that);case CoreEvent_OwnEmoji() when ownEmoji != null:
return ownEmoji(_that);case CoreEvent_Image() when image != null:
return image(_that);case CoreEvent_Upload() when upload != null:
return upload(_that);case CoreEvent_Download() when download != null:
return download(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( Notice notice)?  notice,TResult Function( String channelId,  ChannelAbout about)?  about,TResult Function( String channelId,  List<ActivityRow> rows)?  pinned,TResult Function( String postId,  List<Version> rows)?  versions,TResult Function( String channelId,  List<FoundFile> rows)?  files,TResult Function( List<Device> rows)?  devices,TResult Function()?  passwordChanged,TResult Function()?  deactivated,TResult Function()?  notDeactivated,TResult Function( String key,  String link)?  mfaKey,TResult Function( bool on_)?  mfaChanged,TResult Function( List<AccessToken> rows,  String? created)?  tokens,TResult Function( List<AuthorizedApp> rows)?  apps,TResult Function( Me me,  TeamRights rights)?  me,TResult Function( List<TeamTab> teams,  String teamId,  List<ChannelSection> sections,  List<ChannelRow> messages)?  home,TResult Function( bool online,  bool loaded,  bool needsMfa,  bool needsSecret)?  connection,TResult Function( bool expired)?  signedOut,TResult Function( String id,  PostChanges posts,  bool atEnd,  bool atStart)?  channel,TResult Function( String channelId)?  notLoaded,TResult Function( String channelId)?  notShown,TResult Function( String postId,  String rootId)?  inThread,TResult Function( String url,  LinkPlace place)?  linked,TResult Function( String postId,  String actionId)?  actionDone,TResult Function( Form form)?  form,TResult Function( int number,  bool done,  List<FormProblem> problems)?  formAnswered,TResult Function( int number,  String name,  String typed,  List<Choice> choices)?  formChoices,TResult Function( String channelId,  String rootId,  String text,  List<CommandRow> rows)?  commands,TResult Function( String channelId,  String rootId,  String before,  List<Suggestion> rows)?  suggestions,TResult Function( String query,  int offset,  List<GifChoice> rows,  int? next,  bool failed)?  gifs,TResult Function( String channelId,  String rootId,  String? problem,  String goto)?  commandRan,TResult Function( String terms,  List<ActivityRow> rows,  List<FoundFile> files,  int pages,  bool more,  bool moreFailed,  String? problem,  SearchReach reach)?  found,TResult Function( List<ActivityRow> rows)?  saved,TResult Function( String rootId,  PostChanges posts,  bool older,  bool olderFailed)?  thread,TResult Function( List<ActivityRow> rows,  int mentions,  PlatformInt64? mentionsFrom,  bool mentionsFailed,  PlatformInt64? allFrom,  int threads,  bool older,  bool olderFailed)?  activity,TResult Function( List<DraftRow> rows)?  drafts,TResult Function( List<ScheduledRow> rows)?  scheduled,TResult Function( String message)?  notScheduled,TResult Function( List<PersonRow> rows)?  people,TResult Function( List<OpenChannel> rows)?  directory,TResult Function( String channelId,  List<PersonRow> rows)?  members,TResult Function( String channelId,  List<PersonRow> rows)?  addable,TResult Function( List<GroupRow> rows)?  groups,TResult Function( String teamId,  List<IntegrationList> lists,  String? problem,  IntegrationMade? made,  int number)?  integrations,TResult Function( int number)?  integrationNotChanged,TResult Function( List<JoinableTeam> rows)?  joinableTeams,TResult Function( TeamAbout about)?  teamAbout,TResult Function( String teamId)?  teamJoined,TResult Function( String teamId,  String? link,  bool byEmail,  bool guests,  List<PersonRow> rows)?  invitable,TResult Function( int sent,  List<String> refused)?  invited,TResult Function( ChannelRow channel,  List<String> people)?  opened,TResult Function( String channelId,  String rootId,  String userId,  String name,  bool typing)?  typing,TResult Function( String message)?  failed,TResult Function( String userId,  Uint8List bytes)?  avatar,TResult Function( String teamId,  Uint8List bytes)?  teamIcon,TResult Function( String name,  Uint8List bytes)?  customEmoji,TResult Function( String channelId,  String? postId)?  dateFound,TResult Function( String channelId,  List<(String, String,)> teams)?  commonTeams,TResult Function()?  moved,TResult Function( String fileId,  String link)?  publicLink,TResult Function( String userId,  List<Detail> rows)?  details,TResult Function( List<OwnDetail> rows)?  ownDetails,TResult Function( String id,  List<RichBlock> blocks,  String site)?  terms,TResult Function()?  chosen,TResult Function( List<String> names)?  ownEmoji,TResult Function( String fileId,  Uint8List? bytes)?  image,TResult Function( String id,  Transfer state)?  upload,TResult Function( String fileId,  Transfer state)?  download,required TResult orElse(),}) {final _that = this;
switch (_that) {
case CoreEvent_Notice() when notice != null:
return notice(_that.notice);case CoreEvent_About() when about != null:
return about(_that.channelId,_that.about);case CoreEvent_Pinned() when pinned != null:
return pinned(_that.channelId,_that.rows);case CoreEvent_Versions() when versions != null:
return versions(_that.postId,_that.rows);case CoreEvent_Files() when files != null:
return files(_that.channelId,_that.rows);case CoreEvent_Devices() when devices != null:
return devices(_that.rows);case CoreEvent_PasswordChanged() when passwordChanged != null:
return passwordChanged();case CoreEvent_Deactivated() when deactivated != null:
return deactivated();case CoreEvent_NotDeactivated() when notDeactivated != null:
return notDeactivated();case CoreEvent_MfaKey() when mfaKey != null:
return mfaKey(_that.key,_that.link);case CoreEvent_MfaChanged() when mfaChanged != null:
return mfaChanged(_that.on_);case CoreEvent_Tokens() when tokens != null:
return tokens(_that.rows,_that.created);case CoreEvent_Apps() when apps != null:
return apps(_that.rows);case CoreEvent_Me() when me != null:
return me(_that.me,_that.rights);case CoreEvent_Home() when home != null:
return home(_that.teams,_that.teamId,_that.sections,_that.messages);case CoreEvent_Connection() when connection != null:
return connection(_that.online,_that.loaded,_that.needsMfa,_that.needsSecret);case CoreEvent_SignedOut() when signedOut != null:
return signedOut(_that.expired);case CoreEvent_Channel() when channel != null:
return channel(_that.id,_that.posts,_that.atEnd,_that.atStart);case CoreEvent_NotLoaded() when notLoaded != null:
return notLoaded(_that.channelId);case CoreEvent_NotShown() when notShown != null:
return notShown(_that.channelId);case CoreEvent_InThread() when inThread != null:
return inThread(_that.postId,_that.rootId);case CoreEvent_Linked() when linked != null:
return linked(_that.url,_that.place);case CoreEvent_ActionDone() when actionDone != null:
return actionDone(_that.postId,_that.actionId);case CoreEvent_Form() when form != null:
return form(_that.form);case CoreEvent_FormAnswered() when formAnswered != null:
return formAnswered(_that.number,_that.done,_that.problems);case CoreEvent_FormChoices() when formChoices != null:
return formChoices(_that.number,_that.name,_that.typed,_that.choices);case CoreEvent_Commands() when commands != null:
return commands(_that.channelId,_that.rootId,_that.text,_that.rows);case CoreEvent_Suggestions() when suggestions != null:
return suggestions(_that.channelId,_that.rootId,_that.before,_that.rows);case CoreEvent_Gifs() when gifs != null:
return gifs(_that.query,_that.offset,_that.rows,_that.next,_that.failed);case CoreEvent_CommandRan() when commandRan != null:
return commandRan(_that.channelId,_that.rootId,_that.problem,_that.goto);case CoreEvent_Found() when found != null:
return found(_that.terms,_that.rows,_that.files,_that.pages,_that.more,_that.moreFailed,_that.problem,_that.reach);case CoreEvent_Saved() when saved != null:
return saved(_that.rows);case CoreEvent_Thread() when thread != null:
return thread(_that.rootId,_that.posts,_that.older,_that.olderFailed);case CoreEvent_Activity() when activity != null:
return activity(_that.rows,_that.mentions,_that.mentionsFrom,_that.mentionsFailed,_that.allFrom,_that.threads,_that.older,_that.olderFailed);case CoreEvent_Drafts() when drafts != null:
return drafts(_that.rows);case CoreEvent_Scheduled() when scheduled != null:
return scheduled(_that.rows);case CoreEvent_NotScheduled() when notScheduled != null:
return notScheduled(_that.message);case CoreEvent_People() when people != null:
return people(_that.rows);case CoreEvent_Directory() when directory != null:
return directory(_that.rows);case CoreEvent_Members() when members != null:
return members(_that.channelId,_that.rows);case CoreEvent_Addable() when addable != null:
return addable(_that.channelId,_that.rows);case CoreEvent_Groups() when groups != null:
return groups(_that.rows);case CoreEvent_Integrations() when integrations != null:
return integrations(_that.teamId,_that.lists,_that.problem,_that.made,_that.number);case CoreEvent_IntegrationNotChanged() when integrationNotChanged != null:
return integrationNotChanged(_that.number);case CoreEvent_JoinableTeams() when joinableTeams != null:
return joinableTeams(_that.rows);case CoreEvent_TeamAbout() when teamAbout != null:
return teamAbout(_that.about);case CoreEvent_TeamJoined() when teamJoined != null:
return teamJoined(_that.teamId);case CoreEvent_Invitable() when invitable != null:
return invitable(_that.teamId,_that.link,_that.byEmail,_that.guests,_that.rows);case CoreEvent_Invited() when invited != null:
return invited(_that.sent,_that.refused);case CoreEvent_Opened() when opened != null:
return opened(_that.channel,_that.people);case CoreEvent_Typing() when typing != null:
return typing(_that.channelId,_that.rootId,_that.userId,_that.name,_that.typing);case CoreEvent_Failed() when failed != null:
return failed(_that.message);case CoreEvent_Avatar() when avatar != null:
return avatar(_that.userId,_that.bytes);case CoreEvent_TeamIcon() when teamIcon != null:
return teamIcon(_that.teamId,_that.bytes);case CoreEvent_CustomEmoji() when customEmoji != null:
return customEmoji(_that.name,_that.bytes);case CoreEvent_DateFound() when dateFound != null:
return dateFound(_that.channelId,_that.postId);case CoreEvent_CommonTeams() when commonTeams != null:
return commonTeams(_that.channelId,_that.teams);case CoreEvent_Moved() when moved != null:
return moved();case CoreEvent_PublicLink() when publicLink != null:
return publicLink(_that.fileId,_that.link);case CoreEvent_Details() when details != null:
return details(_that.userId,_that.rows);case CoreEvent_OwnDetails() when ownDetails != null:
return ownDetails(_that.rows);case CoreEvent_Terms() when terms != null:
return terms(_that.id,_that.blocks,_that.site);case CoreEvent_Chosen() when chosen != null:
return chosen();case CoreEvent_OwnEmoji() when ownEmoji != null:
return ownEmoji(_that.names);case CoreEvent_Image() when image != null:
return image(_that.fileId,_that.bytes);case CoreEvent_Upload() when upload != null:
return upload(_that.id,_that.state);case CoreEvent_Download() when download != null:
return download(_that.fileId,_that.state);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( Notice notice)  notice,required TResult Function( String channelId,  ChannelAbout about)  about,required TResult Function( String channelId,  List<ActivityRow> rows)  pinned,required TResult Function( String postId,  List<Version> rows)  versions,required TResult Function( String channelId,  List<FoundFile> rows)  files,required TResult Function( List<Device> rows)  devices,required TResult Function()  passwordChanged,required TResult Function()  deactivated,required TResult Function()  notDeactivated,required TResult Function( String key,  String link)  mfaKey,required TResult Function( bool on_)  mfaChanged,required TResult Function( List<AccessToken> rows,  String? created)  tokens,required TResult Function( List<AuthorizedApp> rows)  apps,required TResult Function( Me me,  TeamRights rights)  me,required TResult Function( List<TeamTab> teams,  String teamId,  List<ChannelSection> sections,  List<ChannelRow> messages)  home,required TResult Function( bool online,  bool loaded,  bool needsMfa,  bool needsSecret)  connection,required TResult Function( bool expired)  signedOut,required TResult Function( String id,  PostChanges posts,  bool atEnd,  bool atStart)  channel,required TResult Function( String channelId)  notLoaded,required TResult Function( String channelId)  notShown,required TResult Function( String postId,  String rootId)  inThread,required TResult Function( String url,  LinkPlace place)  linked,required TResult Function( String postId,  String actionId)  actionDone,required TResult Function( Form form)  form,required TResult Function( int number,  bool done,  List<FormProblem> problems)  formAnswered,required TResult Function( int number,  String name,  String typed,  List<Choice> choices)  formChoices,required TResult Function( String channelId,  String rootId,  String text,  List<CommandRow> rows)  commands,required TResult Function( String channelId,  String rootId,  String before,  List<Suggestion> rows)  suggestions,required TResult Function( String query,  int offset,  List<GifChoice> rows,  int? next,  bool failed)  gifs,required TResult Function( String channelId,  String rootId,  String? problem,  String goto)  commandRan,required TResult Function( String terms,  List<ActivityRow> rows,  List<FoundFile> files,  int pages,  bool more,  bool moreFailed,  String? problem,  SearchReach reach)  found,required TResult Function( List<ActivityRow> rows)  saved,required TResult Function( String rootId,  PostChanges posts,  bool older,  bool olderFailed)  thread,required TResult Function( List<ActivityRow> rows,  int mentions,  PlatformInt64? mentionsFrom,  bool mentionsFailed,  PlatformInt64? allFrom,  int threads,  bool older,  bool olderFailed)  activity,required TResult Function( List<DraftRow> rows)  drafts,required TResult Function( List<ScheduledRow> rows)  scheduled,required TResult Function( String message)  notScheduled,required TResult Function( List<PersonRow> rows)  people,required TResult Function( List<OpenChannel> rows)  directory,required TResult Function( String channelId,  List<PersonRow> rows)  members,required TResult Function( String channelId,  List<PersonRow> rows)  addable,required TResult Function( List<GroupRow> rows)  groups,required TResult Function( String teamId,  List<IntegrationList> lists,  String? problem,  IntegrationMade? made,  int number)  integrations,required TResult Function( int number)  integrationNotChanged,required TResult Function( List<JoinableTeam> rows)  joinableTeams,required TResult Function( TeamAbout about)  teamAbout,required TResult Function( String teamId)  teamJoined,required TResult Function( String teamId,  String? link,  bool byEmail,  bool guests,  List<PersonRow> rows)  invitable,required TResult Function( int sent,  List<String> refused)  invited,required TResult Function( ChannelRow channel,  List<String> people)  opened,required TResult Function( String channelId,  String rootId,  String userId,  String name,  bool typing)  typing,required TResult Function( String message)  failed,required TResult Function( String userId,  Uint8List bytes)  avatar,required TResult Function( String teamId,  Uint8List bytes)  teamIcon,required TResult Function( String name,  Uint8List bytes)  customEmoji,required TResult Function( String channelId,  String? postId)  dateFound,required TResult Function( String channelId,  List<(String, String,)> teams)  commonTeams,required TResult Function()  moved,required TResult Function( String fileId,  String link)  publicLink,required TResult Function( String userId,  List<Detail> rows)  details,required TResult Function( List<OwnDetail> rows)  ownDetails,required TResult Function( String id,  List<RichBlock> blocks,  String site)  terms,required TResult Function()  chosen,required TResult Function( List<String> names)  ownEmoji,required TResult Function( String fileId,  Uint8List? bytes)  image,required TResult Function( String id,  Transfer state)  upload,required TResult Function( String fileId,  Transfer state)  download,}) {final _that = this;
switch (_that) {
case CoreEvent_Notice():
return notice(_that.notice);case CoreEvent_About():
return about(_that.channelId,_that.about);case CoreEvent_Pinned():
return pinned(_that.channelId,_that.rows);case CoreEvent_Versions():
return versions(_that.postId,_that.rows);case CoreEvent_Files():
return files(_that.channelId,_that.rows);case CoreEvent_Devices():
return devices(_that.rows);case CoreEvent_PasswordChanged():
return passwordChanged();case CoreEvent_Deactivated():
return deactivated();case CoreEvent_NotDeactivated():
return notDeactivated();case CoreEvent_MfaKey():
return mfaKey(_that.key,_that.link);case CoreEvent_MfaChanged():
return mfaChanged(_that.on_);case CoreEvent_Tokens():
return tokens(_that.rows,_that.created);case CoreEvent_Apps():
return apps(_that.rows);case CoreEvent_Me():
return me(_that.me,_that.rights);case CoreEvent_Home():
return home(_that.teams,_that.teamId,_that.sections,_that.messages);case CoreEvent_Connection():
return connection(_that.online,_that.loaded,_that.needsMfa,_that.needsSecret);case CoreEvent_SignedOut():
return signedOut(_that.expired);case CoreEvent_Channel():
return channel(_that.id,_that.posts,_that.atEnd,_that.atStart);case CoreEvent_NotLoaded():
return notLoaded(_that.channelId);case CoreEvent_NotShown():
return notShown(_that.channelId);case CoreEvent_InThread():
return inThread(_that.postId,_that.rootId);case CoreEvent_Linked():
return linked(_that.url,_that.place);case CoreEvent_ActionDone():
return actionDone(_that.postId,_that.actionId);case CoreEvent_Form():
return form(_that.form);case CoreEvent_FormAnswered():
return formAnswered(_that.number,_that.done,_that.problems);case CoreEvent_FormChoices():
return formChoices(_that.number,_that.name,_that.typed,_that.choices);case CoreEvent_Commands():
return commands(_that.channelId,_that.rootId,_that.text,_that.rows);case CoreEvent_Suggestions():
return suggestions(_that.channelId,_that.rootId,_that.before,_that.rows);case CoreEvent_Gifs():
return gifs(_that.query,_that.offset,_that.rows,_that.next,_that.failed);case CoreEvent_CommandRan():
return commandRan(_that.channelId,_that.rootId,_that.problem,_that.goto);case CoreEvent_Found():
return found(_that.terms,_that.rows,_that.files,_that.pages,_that.more,_that.moreFailed,_that.problem,_that.reach);case CoreEvent_Saved():
return saved(_that.rows);case CoreEvent_Thread():
return thread(_that.rootId,_that.posts,_that.older,_that.olderFailed);case CoreEvent_Activity():
return activity(_that.rows,_that.mentions,_that.mentionsFrom,_that.mentionsFailed,_that.allFrom,_that.threads,_that.older,_that.olderFailed);case CoreEvent_Drafts():
return drafts(_that.rows);case CoreEvent_Scheduled():
return scheduled(_that.rows);case CoreEvent_NotScheduled():
return notScheduled(_that.message);case CoreEvent_People():
return people(_that.rows);case CoreEvent_Directory():
return directory(_that.rows);case CoreEvent_Members():
return members(_that.channelId,_that.rows);case CoreEvent_Addable():
return addable(_that.channelId,_that.rows);case CoreEvent_Groups():
return groups(_that.rows);case CoreEvent_Integrations():
return integrations(_that.teamId,_that.lists,_that.problem,_that.made,_that.number);case CoreEvent_IntegrationNotChanged():
return integrationNotChanged(_that.number);case CoreEvent_JoinableTeams():
return joinableTeams(_that.rows);case CoreEvent_TeamAbout():
return teamAbout(_that.about);case CoreEvent_TeamJoined():
return teamJoined(_that.teamId);case CoreEvent_Invitable():
return invitable(_that.teamId,_that.link,_that.byEmail,_that.guests,_that.rows);case CoreEvent_Invited():
return invited(_that.sent,_that.refused);case CoreEvent_Opened():
return opened(_that.channel,_that.people);case CoreEvent_Typing():
return typing(_that.channelId,_that.rootId,_that.userId,_that.name,_that.typing);case CoreEvent_Failed():
return failed(_that.message);case CoreEvent_Avatar():
return avatar(_that.userId,_that.bytes);case CoreEvent_TeamIcon():
return teamIcon(_that.teamId,_that.bytes);case CoreEvent_CustomEmoji():
return customEmoji(_that.name,_that.bytes);case CoreEvent_DateFound():
return dateFound(_that.channelId,_that.postId);case CoreEvent_CommonTeams():
return commonTeams(_that.channelId,_that.teams);case CoreEvent_Moved():
return moved();case CoreEvent_PublicLink():
return publicLink(_that.fileId,_that.link);case CoreEvent_Details():
return details(_that.userId,_that.rows);case CoreEvent_OwnDetails():
return ownDetails(_that.rows);case CoreEvent_Terms():
return terms(_that.id,_that.blocks,_that.site);case CoreEvent_Chosen():
return chosen();case CoreEvent_OwnEmoji():
return ownEmoji(_that.names);case CoreEvent_Image():
return image(_that.fileId,_that.bytes);case CoreEvent_Upload():
return upload(_that.id,_that.state);case CoreEvent_Download():
return download(_that.fileId,_that.state);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( Notice notice)?  notice,TResult? Function( String channelId,  ChannelAbout about)?  about,TResult? Function( String channelId,  List<ActivityRow> rows)?  pinned,TResult? Function( String postId,  List<Version> rows)?  versions,TResult? Function( String channelId,  List<FoundFile> rows)?  files,TResult? Function( List<Device> rows)?  devices,TResult? Function()?  passwordChanged,TResult? Function()?  deactivated,TResult? Function()?  notDeactivated,TResult? Function( String key,  String link)?  mfaKey,TResult? Function( bool on_)?  mfaChanged,TResult? Function( List<AccessToken> rows,  String? created)?  tokens,TResult? Function( List<AuthorizedApp> rows)?  apps,TResult? Function( Me me,  TeamRights rights)?  me,TResult? Function( List<TeamTab> teams,  String teamId,  List<ChannelSection> sections,  List<ChannelRow> messages)?  home,TResult? Function( bool online,  bool loaded,  bool needsMfa,  bool needsSecret)?  connection,TResult? Function( bool expired)?  signedOut,TResult? Function( String id,  PostChanges posts,  bool atEnd,  bool atStart)?  channel,TResult? Function( String channelId)?  notLoaded,TResult? Function( String channelId)?  notShown,TResult? Function( String postId,  String rootId)?  inThread,TResult? Function( String url,  LinkPlace place)?  linked,TResult? Function( String postId,  String actionId)?  actionDone,TResult? Function( Form form)?  form,TResult? Function( int number,  bool done,  List<FormProblem> problems)?  formAnswered,TResult? Function( int number,  String name,  String typed,  List<Choice> choices)?  formChoices,TResult? Function( String channelId,  String rootId,  String text,  List<CommandRow> rows)?  commands,TResult? Function( String channelId,  String rootId,  String before,  List<Suggestion> rows)?  suggestions,TResult? Function( String query,  int offset,  List<GifChoice> rows,  int? next,  bool failed)?  gifs,TResult? Function( String channelId,  String rootId,  String? problem,  String goto)?  commandRan,TResult? Function( String terms,  List<ActivityRow> rows,  List<FoundFile> files,  int pages,  bool more,  bool moreFailed,  String? problem,  SearchReach reach)?  found,TResult? Function( List<ActivityRow> rows)?  saved,TResult? Function( String rootId,  PostChanges posts,  bool older,  bool olderFailed)?  thread,TResult? Function( List<ActivityRow> rows,  int mentions,  PlatformInt64? mentionsFrom,  bool mentionsFailed,  PlatformInt64? allFrom,  int threads,  bool older,  bool olderFailed)?  activity,TResult? Function( List<DraftRow> rows)?  drafts,TResult? Function( List<ScheduledRow> rows)?  scheduled,TResult? Function( String message)?  notScheduled,TResult? Function( List<PersonRow> rows)?  people,TResult? Function( List<OpenChannel> rows)?  directory,TResult? Function( String channelId,  List<PersonRow> rows)?  members,TResult? Function( String channelId,  List<PersonRow> rows)?  addable,TResult? Function( List<GroupRow> rows)?  groups,TResult? Function( String teamId,  List<IntegrationList> lists,  String? problem,  IntegrationMade? made,  int number)?  integrations,TResult? Function( int number)?  integrationNotChanged,TResult? Function( List<JoinableTeam> rows)?  joinableTeams,TResult? Function( TeamAbout about)?  teamAbout,TResult? Function( String teamId)?  teamJoined,TResult? Function( String teamId,  String? link,  bool byEmail,  bool guests,  List<PersonRow> rows)?  invitable,TResult? Function( int sent,  List<String> refused)?  invited,TResult? Function( ChannelRow channel,  List<String> people)?  opened,TResult? Function( String channelId,  String rootId,  String userId,  String name,  bool typing)?  typing,TResult? Function( String message)?  failed,TResult? Function( String userId,  Uint8List bytes)?  avatar,TResult? Function( String teamId,  Uint8List bytes)?  teamIcon,TResult? Function( String name,  Uint8List bytes)?  customEmoji,TResult? Function( String channelId,  String? postId)?  dateFound,TResult? Function( String channelId,  List<(String, String,)> teams)?  commonTeams,TResult? Function()?  moved,TResult? Function( String fileId,  String link)?  publicLink,TResult? Function( String userId,  List<Detail> rows)?  details,TResult? Function( List<OwnDetail> rows)?  ownDetails,TResult? Function( String id,  List<RichBlock> blocks,  String site)?  terms,TResult? Function()?  chosen,TResult? Function( List<String> names)?  ownEmoji,TResult? Function( String fileId,  Uint8List? bytes)?  image,TResult? Function( String id,  Transfer state)?  upload,TResult? Function( String fileId,  Transfer state)?  download,}) {final _that = this;
switch (_that) {
case CoreEvent_Notice() when notice != null:
return notice(_that.notice);case CoreEvent_About() when about != null:
return about(_that.channelId,_that.about);case CoreEvent_Pinned() when pinned != null:
return pinned(_that.channelId,_that.rows);case CoreEvent_Versions() when versions != null:
return versions(_that.postId,_that.rows);case CoreEvent_Files() when files != null:
return files(_that.channelId,_that.rows);case CoreEvent_Devices() when devices != null:
return devices(_that.rows);case CoreEvent_PasswordChanged() when passwordChanged != null:
return passwordChanged();case CoreEvent_Deactivated() when deactivated != null:
return deactivated();case CoreEvent_NotDeactivated() when notDeactivated != null:
return notDeactivated();case CoreEvent_MfaKey() when mfaKey != null:
return mfaKey(_that.key,_that.link);case CoreEvent_MfaChanged() when mfaChanged != null:
return mfaChanged(_that.on_);case CoreEvent_Tokens() when tokens != null:
return tokens(_that.rows,_that.created);case CoreEvent_Apps() when apps != null:
return apps(_that.rows);case CoreEvent_Me() when me != null:
return me(_that.me,_that.rights);case CoreEvent_Home() when home != null:
return home(_that.teams,_that.teamId,_that.sections,_that.messages);case CoreEvent_Connection() when connection != null:
return connection(_that.online,_that.loaded,_that.needsMfa,_that.needsSecret);case CoreEvent_SignedOut() when signedOut != null:
return signedOut(_that.expired);case CoreEvent_Channel() when channel != null:
return channel(_that.id,_that.posts,_that.atEnd,_that.atStart);case CoreEvent_NotLoaded() when notLoaded != null:
return notLoaded(_that.channelId);case CoreEvent_NotShown() when notShown != null:
return notShown(_that.channelId);case CoreEvent_InThread() when inThread != null:
return inThread(_that.postId,_that.rootId);case CoreEvent_Linked() when linked != null:
return linked(_that.url,_that.place);case CoreEvent_ActionDone() when actionDone != null:
return actionDone(_that.postId,_that.actionId);case CoreEvent_Form() when form != null:
return form(_that.form);case CoreEvent_FormAnswered() when formAnswered != null:
return formAnswered(_that.number,_that.done,_that.problems);case CoreEvent_FormChoices() when formChoices != null:
return formChoices(_that.number,_that.name,_that.typed,_that.choices);case CoreEvent_Commands() when commands != null:
return commands(_that.channelId,_that.rootId,_that.text,_that.rows);case CoreEvent_Suggestions() when suggestions != null:
return suggestions(_that.channelId,_that.rootId,_that.before,_that.rows);case CoreEvent_Gifs() when gifs != null:
return gifs(_that.query,_that.offset,_that.rows,_that.next,_that.failed);case CoreEvent_CommandRan() when commandRan != null:
return commandRan(_that.channelId,_that.rootId,_that.problem,_that.goto);case CoreEvent_Found() when found != null:
return found(_that.terms,_that.rows,_that.files,_that.pages,_that.more,_that.moreFailed,_that.problem,_that.reach);case CoreEvent_Saved() when saved != null:
return saved(_that.rows);case CoreEvent_Thread() when thread != null:
return thread(_that.rootId,_that.posts,_that.older,_that.olderFailed);case CoreEvent_Activity() when activity != null:
return activity(_that.rows,_that.mentions,_that.mentionsFrom,_that.mentionsFailed,_that.allFrom,_that.threads,_that.older,_that.olderFailed);case CoreEvent_Drafts() when drafts != null:
return drafts(_that.rows);case CoreEvent_Scheduled() when scheduled != null:
return scheduled(_that.rows);case CoreEvent_NotScheduled() when notScheduled != null:
return notScheduled(_that.message);case CoreEvent_People() when people != null:
return people(_that.rows);case CoreEvent_Directory() when directory != null:
return directory(_that.rows);case CoreEvent_Members() when members != null:
return members(_that.channelId,_that.rows);case CoreEvent_Addable() when addable != null:
return addable(_that.channelId,_that.rows);case CoreEvent_Groups() when groups != null:
return groups(_that.rows);case CoreEvent_Integrations() when integrations != null:
return integrations(_that.teamId,_that.lists,_that.problem,_that.made,_that.number);case CoreEvent_IntegrationNotChanged() when integrationNotChanged != null:
return integrationNotChanged(_that.number);case CoreEvent_JoinableTeams() when joinableTeams != null:
return joinableTeams(_that.rows);case CoreEvent_TeamAbout() when teamAbout != null:
return teamAbout(_that.about);case CoreEvent_TeamJoined() when teamJoined != null:
return teamJoined(_that.teamId);case CoreEvent_Invitable() when invitable != null:
return invitable(_that.teamId,_that.link,_that.byEmail,_that.guests,_that.rows);case CoreEvent_Invited() when invited != null:
return invited(_that.sent,_that.refused);case CoreEvent_Opened() when opened != null:
return opened(_that.channel,_that.people);case CoreEvent_Typing() when typing != null:
return typing(_that.channelId,_that.rootId,_that.userId,_that.name,_that.typing);case CoreEvent_Failed() when failed != null:
return failed(_that.message);case CoreEvent_Avatar() when avatar != null:
return avatar(_that.userId,_that.bytes);case CoreEvent_TeamIcon() when teamIcon != null:
return teamIcon(_that.teamId,_that.bytes);case CoreEvent_CustomEmoji() when customEmoji != null:
return customEmoji(_that.name,_that.bytes);case CoreEvent_DateFound() when dateFound != null:
return dateFound(_that.channelId,_that.postId);case CoreEvent_CommonTeams() when commonTeams != null:
return commonTeams(_that.channelId,_that.teams);case CoreEvent_Moved() when moved != null:
return moved();case CoreEvent_PublicLink() when publicLink != null:
return publicLink(_that.fileId,_that.link);case CoreEvent_Details() when details != null:
return details(_that.userId,_that.rows);case CoreEvent_OwnDetails() when ownDetails != null:
return ownDetails(_that.rows);case CoreEvent_Terms() when terms != null:
return terms(_that.id,_that.blocks,_that.site);case CoreEvent_Chosen() when chosen != null:
return chosen();case CoreEvent_OwnEmoji() when ownEmoji != null:
return ownEmoji(_that.names);case CoreEvent_Image() when image != null:
return image(_that.fileId,_that.bytes);case CoreEvent_Upload() when upload != null:
return upload(_that.id,_that.state);case CoreEvent_Download() when download != null:
return download(_that.fileId,_that.state);case _:
  return null;

}
}

}

/// @nodoc


class CoreEvent_Notice extends CoreEvent {
  const CoreEvent_Notice({required this.notice}): super._();
  

/// What to say.
 final  Notice notice;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_NoticeCopyWith<CoreEvent_Notice> get copyWith => _$CoreEvent_NoticeCopyWithImpl<CoreEvent_Notice>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Notice&&(identical(other.notice, notice) || other.notice == notice));
}


@override
int get hashCode {
    return Object.hash(runtimeType,notice);
}

@override
String toString() {
    return 'CoreEvent.notice(notice: $notice)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_NoticeCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_NoticeCopyWith(CoreEvent_Notice value, $Res Function(CoreEvent_Notice) _then) = _$CoreEvent_NoticeCopyWithImpl;
@useResult
$Res call({
 Notice notice
});




}
/// @nodoc
class _$CoreEvent_NoticeCopyWithImpl<$Res>
    implements $CoreEvent_NoticeCopyWith<$Res> {
  _$CoreEvent_NoticeCopyWithImpl(this._self, this._then);

  final CoreEvent_Notice _self;
  final $Res Function(CoreEvent_Notice) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? notice = null,}) {
  return _then(CoreEvent_Notice(
notice: null == notice ? _self.notice : notice // ignore: cast_nullable_to_non_nullable
as Notice,
  ));
}


}

/// @nodoc


class CoreEvent_About extends CoreEvent {
  const CoreEvent_About({required this.channelId, required this.about}): super._();
  

/// The channel.
 final  String channelId;
/// What there is to know.
 final  ChannelAbout about;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_AboutCopyWith<CoreEvent_About> get copyWith => _$CoreEvent_AboutCopyWithImpl<CoreEvent_About>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_About&&(identical(other.channelId, channelId) || other.channelId == channelId)&&(identical(other.about, about) || other.about == about));
}


@override
int get hashCode {
    return Object.hash(runtimeType,channelId,about);
}

@override
String toString() {
    return 'CoreEvent.about(channelId: $channelId, about: $about)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_AboutCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_AboutCopyWith(CoreEvent_About value, $Res Function(CoreEvent_About) _then) = _$CoreEvent_AboutCopyWithImpl;
@useResult
$Res call({
 String channelId, ChannelAbout about
});




}
/// @nodoc
class _$CoreEvent_AboutCopyWithImpl<$Res>
    implements $CoreEvent_AboutCopyWith<$Res> {
  _$CoreEvent_AboutCopyWithImpl(this._self, this._then);

  final CoreEvent_About _self;
  final $Res Function(CoreEvent_About) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? channelId = null,Object? about = null,}) {
  return _then(CoreEvent_About(
channelId: null == channelId ? _self.channelId : channelId // ignore: cast_nullable_to_non_nullable
as String,about: null == about ? _self.about : about // ignore: cast_nullable_to_non_nullable
as ChannelAbout,
  ));
}


}

/// @nodoc


class CoreEvent_Pinned extends CoreEvent {
  const CoreEvent_Pinned({required this.channelId, required  List<ActivityRow> rows}): _rows = rows,super._();
  

/// The channel.
 final  String channelId;
/// The messages.
 final  List<ActivityRow> _rows;
/// The messages.
 List<ActivityRow> get rows {
  if (_rows is EqualUnmodifiableListView) return _rows;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_rows);
}


/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_PinnedCopyWith<CoreEvent_Pinned> get copyWith => _$CoreEvent_PinnedCopyWithImpl<CoreEvent_Pinned>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Pinned&&(identical(other.channelId, channelId) || other.channelId == channelId)&&const DeepCollectionEquality().equals(other.rows, _rows));
}


@override
int get hashCode {
    return Object.hash(runtimeType,channelId,const DeepCollectionEquality().hash(_rows));
}

@override
String toString() {
    return 'CoreEvent.pinned(channelId: $channelId, rows: $rows)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_PinnedCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_PinnedCopyWith(CoreEvent_Pinned value, $Res Function(CoreEvent_Pinned) _then) = _$CoreEvent_PinnedCopyWithImpl;
@useResult
$Res call({
 String channelId, List<ActivityRow> rows
});




}
/// @nodoc
class _$CoreEvent_PinnedCopyWithImpl<$Res>
    implements $CoreEvent_PinnedCopyWith<$Res> {
  _$CoreEvent_PinnedCopyWithImpl(this._self, this._then);

  final CoreEvent_Pinned _self;
  final $Res Function(CoreEvent_Pinned) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? channelId = null,Object? rows = null,}) {
  return _then(CoreEvent_Pinned(
channelId: null == channelId ? _self.channelId : channelId // ignore: cast_nullable_to_non_nullable
as String,rows: null == rows ? _self._rows : rows // ignore: cast_nullable_to_non_nullable
as List<ActivityRow>,
  ));
}


}

/// @nodoc


class CoreEvent_Versions extends CoreEvent {
  const CoreEvent_Versions({required this.postId, required  List<Version> rows}): _rows = rows,super._();
  

/// The message.
 final  String postId;
/// The message as it is, then each earlier version, newest first.
 final  List<Version> _rows;
/// The message as it is, then each earlier version, newest first.
 List<Version> get rows {
  if (_rows is EqualUnmodifiableListView) return _rows;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_rows);
}


/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_VersionsCopyWith<CoreEvent_Versions> get copyWith => _$CoreEvent_VersionsCopyWithImpl<CoreEvent_Versions>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Versions&&(identical(other.postId, postId) || other.postId == postId)&&const DeepCollectionEquality().equals(other.rows, _rows));
}


@override
int get hashCode {
    return Object.hash(runtimeType,postId,const DeepCollectionEquality().hash(_rows));
}

@override
String toString() {
    return 'CoreEvent.versions(postId: $postId, rows: $rows)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_VersionsCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_VersionsCopyWith(CoreEvent_Versions value, $Res Function(CoreEvent_Versions) _then) = _$CoreEvent_VersionsCopyWithImpl;
@useResult
$Res call({
 String postId, List<Version> rows
});




}
/// @nodoc
class _$CoreEvent_VersionsCopyWithImpl<$Res>
    implements $CoreEvent_VersionsCopyWith<$Res> {
  _$CoreEvent_VersionsCopyWithImpl(this._self, this._then);

  final CoreEvent_Versions _self;
  final $Res Function(CoreEvent_Versions) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? postId = null,Object? rows = null,}) {
  return _then(CoreEvent_Versions(
postId: null == postId ? _self.postId : postId // ignore: cast_nullable_to_non_nullable
as String,rows: null == rows ? _self._rows : rows // ignore: cast_nullable_to_non_nullable
as List<Version>,
  ));
}


}

/// @nodoc


class CoreEvent_Files extends CoreEvent {
  const CoreEvent_Files({required this.channelId, required  List<FoundFile> rows}): _rows = rows,super._();
  

/// The channel.
 final  String channelId;
/// The files.
 final  List<FoundFile> _rows;
/// The files.
 List<FoundFile> get rows {
  if (_rows is EqualUnmodifiableListView) return _rows;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_rows);
}


/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_FilesCopyWith<CoreEvent_Files> get copyWith => _$CoreEvent_FilesCopyWithImpl<CoreEvent_Files>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Files&&(identical(other.channelId, channelId) || other.channelId == channelId)&&const DeepCollectionEquality().equals(other.rows, _rows));
}


@override
int get hashCode {
    return Object.hash(runtimeType,channelId,const DeepCollectionEquality().hash(_rows));
}

@override
String toString() {
    return 'CoreEvent.files(channelId: $channelId, rows: $rows)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_FilesCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_FilesCopyWith(CoreEvent_Files value, $Res Function(CoreEvent_Files) _then) = _$CoreEvent_FilesCopyWithImpl;
@useResult
$Res call({
 String channelId, List<FoundFile> rows
});




}
/// @nodoc
class _$CoreEvent_FilesCopyWithImpl<$Res>
    implements $CoreEvent_FilesCopyWith<$Res> {
  _$CoreEvent_FilesCopyWithImpl(this._self, this._then);

  final CoreEvent_Files _self;
  final $Res Function(CoreEvent_Files) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? channelId = null,Object? rows = null,}) {
  return _then(CoreEvent_Files(
channelId: null == channelId ? _self.channelId : channelId // ignore: cast_nullable_to_non_nullable
as String,rows: null == rows ? _self._rows : rows // ignore: cast_nullable_to_non_nullable
as List<FoundFile>,
  ));
}


}

/// @nodoc


class CoreEvent_Devices extends CoreEvent {
  const CoreEvent_Devices({required  List<Device> rows}): _rows = rows,super._();
  

/// The devices.
 final  List<Device> _rows;
/// The devices.
 List<Device> get rows {
  if (_rows is EqualUnmodifiableListView) return _rows;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_rows);
}


/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_DevicesCopyWith<CoreEvent_Devices> get copyWith => _$CoreEvent_DevicesCopyWithImpl<CoreEvent_Devices>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Devices&&const DeepCollectionEquality().equals(other.rows, _rows));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_rows));
}

@override
String toString() {
    return 'CoreEvent.devices(rows: $rows)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_DevicesCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_DevicesCopyWith(CoreEvent_Devices value, $Res Function(CoreEvent_Devices) _then) = _$CoreEvent_DevicesCopyWithImpl;
@useResult
$Res call({
 List<Device> rows
});




}
/// @nodoc
class _$CoreEvent_DevicesCopyWithImpl<$Res>
    implements $CoreEvent_DevicesCopyWith<$Res> {
  _$CoreEvent_DevicesCopyWithImpl(this._self, this._then);

  final CoreEvent_Devices _self;
  final $Res Function(CoreEvent_Devices) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? rows = null,}) {
  return _then(CoreEvent_Devices(
rows: null == rows ? _self._rows : rows // ignore: cast_nullable_to_non_nullable
as List<Device>,
  ));
}


}

/// @nodoc


class CoreEvent_PasswordChanged extends CoreEvent {
  const CoreEvent_PasswordChanged(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_PasswordChanged);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'CoreEvent.passwordChanged()';
}


}




/// @nodoc


class CoreEvent_Deactivated extends CoreEvent {
  const CoreEvent_Deactivated(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Deactivated);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'CoreEvent.deactivated()';
}


}




/// @nodoc


class CoreEvent_NotDeactivated extends CoreEvent {
  const CoreEvent_NotDeactivated(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_NotDeactivated);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'CoreEvent.notDeactivated()';
}


}




/// @nodoc


class CoreEvent_MfaKey extends CoreEvent {
  const CoreEvent_MfaKey({required this.key, required this.link}): super._();
  

/// The key, to type.
 final  String key;
/// What opens an authenticator app on this phone with it.
 final  String link;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_MfaKeyCopyWith<CoreEvent_MfaKey> get copyWith => _$CoreEvent_MfaKeyCopyWithImpl<CoreEvent_MfaKey>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_MfaKey&&(identical(other.key, key) || other.key == key)&&(identical(other.link, link) || other.link == link));
}


@override
int get hashCode {
    return Object.hash(runtimeType,key,link);
}

@override
String toString() {
    return 'CoreEvent.mfaKey(key: $key, link: $link)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_MfaKeyCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_MfaKeyCopyWith(CoreEvent_MfaKey value, $Res Function(CoreEvent_MfaKey) _then) = _$CoreEvent_MfaKeyCopyWithImpl;
@useResult
$Res call({
 String key, String link
});




}
/// @nodoc
class _$CoreEvent_MfaKeyCopyWithImpl<$Res>
    implements $CoreEvent_MfaKeyCopyWith<$Res> {
  _$CoreEvent_MfaKeyCopyWithImpl(this._self, this._then);

  final CoreEvent_MfaKey _self;
  final $Res Function(CoreEvent_MfaKey) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? key = null,Object? link = null,}) {
  return _then(CoreEvent_MfaKey(
key: null == key ? _self.key : key // ignore: cast_nullable_to_non_nullable
as String,link: null == link ? _self.link : link // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class CoreEvent_MfaChanged extends CoreEvent {
  const CoreEvent_MfaChanged({required this.on_}): super._();
  

/// It does.
 final  bool on_;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_MfaChangedCopyWith<CoreEvent_MfaChanged> get copyWith => _$CoreEvent_MfaChangedCopyWithImpl<CoreEvent_MfaChanged>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_MfaChanged&&(identical(other.on_, on_) || other.on_ == on_));
}


@override
int get hashCode {
    return Object.hash(runtimeType,on_);
}

@override
String toString() {
    return 'CoreEvent.mfaChanged(on_: $on_)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_MfaChangedCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_MfaChangedCopyWith(CoreEvent_MfaChanged value, $Res Function(CoreEvent_MfaChanged) _then) = _$CoreEvent_MfaChangedCopyWithImpl;
@useResult
$Res call({
 bool on_
});




}
/// @nodoc
class _$CoreEvent_MfaChangedCopyWithImpl<$Res>
    implements $CoreEvent_MfaChangedCopyWith<$Res> {
  _$CoreEvent_MfaChangedCopyWithImpl(this._self, this._then);

  final CoreEvent_MfaChanged _self;
  final $Res Function(CoreEvent_MfaChanged) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? on_ = null,}) {
  return _then(CoreEvent_MfaChanged(
on_: null == on_ ? _self.on_ : on_ // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class CoreEvent_Tokens extends CoreEvent {
  const CoreEvent_Tokens({required  List<AccessToken> rows, this.created}): _rows = rows,super._();
  

/// The tokens.
 final  List<AccessToken> _rows;
/// The tokens.
 List<AccessToken> get rows {
  if (_rows is EqualUnmodifiableListView) return _rows;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_rows);
}

/// The secret of the one just made, which is never sent again.
 final  String? created;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_TokensCopyWith<CoreEvent_Tokens> get copyWith => _$CoreEvent_TokensCopyWithImpl<CoreEvent_Tokens>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Tokens&&const DeepCollectionEquality().equals(other.rows, _rows)&&(identical(other.created, created) || other.created == created));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_rows),created);
}

@override
String toString() {
    return 'CoreEvent.tokens(rows: $rows, created: $created)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_TokensCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_TokensCopyWith(CoreEvent_Tokens value, $Res Function(CoreEvent_Tokens) _then) = _$CoreEvent_TokensCopyWithImpl;
@useResult
$Res call({
 List<AccessToken> rows, String? created
});




}
/// @nodoc
class _$CoreEvent_TokensCopyWithImpl<$Res>
    implements $CoreEvent_TokensCopyWith<$Res> {
  _$CoreEvent_TokensCopyWithImpl(this._self, this._then);

  final CoreEvent_Tokens _self;
  final $Res Function(CoreEvent_Tokens) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? rows = null,Object? created = freezed,}) {
  return _then(CoreEvent_Tokens(
rows: null == rows ? _self._rows : rows // ignore: cast_nullable_to_non_nullable
as List<AccessToken>,created: freezed == created ? _self.created : created // ignore: cast_nullable_to_non_nullable
as String?,
  ));
}


}

/// @nodoc


class CoreEvent_Apps extends CoreEvent {
  const CoreEvent_Apps({required  List<AuthorizedApp> rows}): _rows = rows,super._();
  

/// The apps.
 final  List<AuthorizedApp> _rows;
/// The apps.
 List<AuthorizedApp> get rows {
  if (_rows is EqualUnmodifiableListView) return _rows;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_rows);
}


/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_AppsCopyWith<CoreEvent_Apps> get copyWith => _$CoreEvent_AppsCopyWithImpl<CoreEvent_Apps>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Apps&&const DeepCollectionEquality().equals(other.rows, _rows));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_rows));
}

@override
String toString() {
    return 'CoreEvent.apps(rows: $rows)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_AppsCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_AppsCopyWith(CoreEvent_Apps value, $Res Function(CoreEvent_Apps) _then) = _$CoreEvent_AppsCopyWithImpl;
@useResult
$Res call({
 List<AuthorizedApp> rows
});




}
/// @nodoc
class _$CoreEvent_AppsCopyWithImpl<$Res>
    implements $CoreEvent_AppsCopyWith<$Res> {
  _$CoreEvent_AppsCopyWithImpl(this._self, this._then);

  final CoreEvent_Apps _self;
  final $Res Function(CoreEvent_Apps) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? rows = null,}) {
  return _then(CoreEvent_Apps(
rows: null == rows ? _self._rows : rows // ignore: cast_nullable_to_non_nullable
as List<AuthorizedApp>,
  ));
}


}

/// @nodoc


class CoreEvent_Me extends CoreEvent {
  const CoreEvent_Me({required this.me, required this.rights}): super._();
  

/// The signed-in user.
 final  Me me;
/// What they may do in the open team.
 final  TeamRights rights;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_MeCopyWith<CoreEvent_Me> get copyWith => _$CoreEvent_MeCopyWithImpl<CoreEvent_Me>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Me&&(identical(other.me, me) || other.me == me)&&(identical(other.rights, rights) || other.rights == rights));
}


@override
int get hashCode {
    return Object.hash(runtimeType,me,rights);
}

@override
String toString() {
    return 'CoreEvent.me(me: $me, rights: $rights)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_MeCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_MeCopyWith(CoreEvent_Me value, $Res Function(CoreEvent_Me) _then) = _$CoreEvent_MeCopyWithImpl;
@useResult
$Res call({
 Me me, TeamRights rights
});




}
/// @nodoc
class _$CoreEvent_MeCopyWithImpl<$Res>
    implements $CoreEvent_MeCopyWith<$Res> {
  _$CoreEvent_MeCopyWithImpl(this._self, this._then);

  final CoreEvent_Me _self;
  final $Res Function(CoreEvent_Me) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? me = null,Object? rights = null,}) {
  return _then(CoreEvent_Me(
me: null == me ? _self.me : me // ignore: cast_nullable_to_non_nullable
as Me,rights: null == rights ? _self.rights : rights // ignore: cast_nullable_to_non_nullable
as TeamRights,
  ));
}


}

/// @nodoc


class CoreEvent_Home extends CoreEvent {
  const CoreEvent_Home({required  List<TeamTab> teams, required this.teamId, required  List<ChannelSection> sections, required  List<ChannelRow> messages}): _teams = teams,_sections = sections,_messages = messages,super._();
  

/// Every team.
 final  List<TeamTab> _teams;
/// Every team.
 List<TeamTab> get teams {
  if (_teams is EqualUnmodifiableListView) return _teams;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_teams);
}

/// The open team.
 final  String teamId;
/// Its channels, in the user's own order, without the Direct Messages
/// category: `messages` has those.
 final  List<ChannelSection> _sections;
/// Its channels, in the user's own order, without the Direct Messages
/// category: `messages` has those.
 List<ChannelSection> get sections {
  if (_sections is EqualUnmodifiableListView) return _sections;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_sections);
}

/// Every direct and group message, newest first.
 final  List<ChannelRow> _messages;
/// Every direct and group message, newest first.
 List<ChannelRow> get messages {
  if (_messages is EqualUnmodifiableListView) return _messages;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_messages);
}


/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_HomeCopyWith<CoreEvent_Home> get copyWith => _$CoreEvent_HomeCopyWithImpl<CoreEvent_Home>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Home&&const DeepCollectionEquality().equals(other.teams, _teams)&&(identical(other.teamId, teamId) || other.teamId == teamId)&&const DeepCollectionEquality().equals(other.sections, _sections)&&const DeepCollectionEquality().equals(other.messages, _messages));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_teams),teamId,const DeepCollectionEquality().hash(_sections),const DeepCollectionEquality().hash(_messages));
}

@override
String toString() {
    return 'CoreEvent.home(teams: $teams, teamId: $teamId, sections: $sections, messages: $messages)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_HomeCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_HomeCopyWith(CoreEvent_Home value, $Res Function(CoreEvent_Home) _then) = _$CoreEvent_HomeCopyWithImpl;
@useResult
$Res call({
 List<TeamTab> teams, String teamId, List<ChannelSection> sections, List<ChannelRow> messages
});




}
/// @nodoc
class _$CoreEvent_HomeCopyWithImpl<$Res>
    implements $CoreEvent_HomeCopyWith<$Res> {
  _$CoreEvent_HomeCopyWithImpl(this._self, this._then);

  final CoreEvent_Home _self;
  final $Res Function(CoreEvent_Home) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? teams = null,Object? teamId = null,Object? sections = null,Object? messages = null,}) {
  return _then(CoreEvent_Home(
teams: null == teams ? _self._teams : teams // ignore: cast_nullable_to_non_nullable
as List<TeamTab>,teamId: null == teamId ? _self.teamId : teamId // ignore: cast_nullable_to_non_nullable
as String,sections: null == sections ? _self._sections : sections // ignore: cast_nullable_to_non_nullable
as List<ChannelSection>,messages: null == messages ? _self._messages : messages // ignore: cast_nullable_to_non_nullable
as List<ChannelRow>,
  ));
}


}

/// @nodoc


class CoreEvent_Connection extends CoreEvent {
  const CoreEvent_Connection({required this.online, required this.loaded, required this.needsMfa, required this.needsSecret}): super._();
  

/// It answers, or has only just stopped.
 final  bool online;
/// Everything has come from it once, so a list that is empty is empty.
 final  bool loaded;
/// It shows nothing until the user has multi-factor authentication.
 final  bool needsMfa;
/// A proxy in front of it wants another authentication secret than
/// the account has.
 final  bool needsSecret;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_ConnectionCopyWith<CoreEvent_Connection> get copyWith => _$CoreEvent_ConnectionCopyWithImpl<CoreEvent_Connection>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Connection&&(identical(other.online, online) || other.online == online)&&(identical(other.loaded, loaded) || other.loaded == loaded)&&(identical(other.needsMfa, needsMfa) || other.needsMfa == needsMfa)&&(identical(other.needsSecret, needsSecret) || other.needsSecret == needsSecret));
}


@override
int get hashCode {
    return Object.hash(runtimeType,online,loaded,needsMfa,needsSecret);
}

@override
String toString() {
    return 'CoreEvent.connection(online: $online, loaded: $loaded, needsMfa: $needsMfa, needsSecret: $needsSecret)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_ConnectionCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_ConnectionCopyWith(CoreEvent_Connection value, $Res Function(CoreEvent_Connection) _then) = _$CoreEvent_ConnectionCopyWithImpl;
@useResult
$Res call({
 bool online, bool loaded, bool needsMfa, bool needsSecret
});




}
/// @nodoc
class _$CoreEvent_ConnectionCopyWithImpl<$Res>
    implements $CoreEvent_ConnectionCopyWith<$Res> {
  _$CoreEvent_ConnectionCopyWithImpl(this._self, this._then);

  final CoreEvent_Connection _self;
  final $Res Function(CoreEvent_Connection) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? online = null,Object? loaded = null,Object? needsMfa = null,Object? needsSecret = null,}) {
  return _then(CoreEvent_Connection(
online: null == online ? _self.online : online // ignore: cast_nullable_to_non_nullable
as bool,loaded: null == loaded ? _self.loaded : loaded // ignore: cast_nullable_to_non_nullable
as bool,needsMfa: null == needsMfa ? _self.needsMfa : needsMfa // ignore: cast_nullable_to_non_nullable
as bool,needsSecret: null == needsSecret ? _self.needsSecret : needsSecret // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class CoreEvent_SignedOut extends CoreEvent {
  const CoreEvent_SignedOut({required this.expired}): super._();
  

/// The server ended the session, and the user has to sign in again.
 final  bool expired;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_SignedOutCopyWith<CoreEvent_SignedOut> get copyWith => _$CoreEvent_SignedOutCopyWithImpl<CoreEvent_SignedOut>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_SignedOut&&(identical(other.expired, expired) || other.expired == expired));
}


@override
int get hashCode {
    return Object.hash(runtimeType,expired);
}

@override
String toString() {
    return 'CoreEvent.signedOut(expired: $expired)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_SignedOutCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_SignedOutCopyWith(CoreEvent_SignedOut value, $Res Function(CoreEvent_SignedOut) _then) = _$CoreEvent_SignedOutCopyWithImpl;
@useResult
$Res call({
 bool expired
});




}
/// @nodoc
class _$CoreEvent_SignedOutCopyWithImpl<$Res>
    implements $CoreEvent_SignedOutCopyWith<$Res> {
  _$CoreEvent_SignedOutCopyWithImpl(this._self, this._then);

  final CoreEvent_SignedOut _self;
  final $Res Function(CoreEvent_SignedOut) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? expired = null,}) {
  return _then(CoreEvent_SignedOut(
expired: null == expired ? _self.expired : expired // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class CoreEvent_Channel extends CoreEvent {
  const CoreEvent_Channel({required this.id, required this.posts, required this.atEnd, required this.atStart}): super._();
  

/// Channel id.
 final  String id;
/// Its messages.
 final  PostChanges posts;
/// They run to the newest one. After `show_message` they can stop
/// short of it, and `load_newer` brings the next.
 final  bool atEnd;
/// They run from the channel's first one.
 final  bool atStart;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_ChannelCopyWith<CoreEvent_Channel> get copyWith => _$CoreEvent_ChannelCopyWithImpl<CoreEvent_Channel>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Channel&&(identical(other.id, id) || other.id == id)&&(identical(other.posts, posts) || other.posts == posts)&&(identical(other.atEnd, atEnd) || other.atEnd == atEnd)&&(identical(other.atStart, atStart) || other.atStart == atStart));
}


@override
int get hashCode {
    return Object.hash(runtimeType,id,posts,atEnd,atStart);
}

@override
String toString() {
    return 'CoreEvent.channel(id: $id, posts: $posts, atEnd: $atEnd, atStart: $atStart)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_ChannelCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_ChannelCopyWith(CoreEvent_Channel value, $Res Function(CoreEvent_Channel) _then) = _$CoreEvent_ChannelCopyWithImpl;
@useResult
$Res call({
 String id, PostChanges posts, bool atEnd, bool atStart
});




}
/// @nodoc
class _$CoreEvent_ChannelCopyWithImpl<$Res>
    implements $CoreEvent_ChannelCopyWith<$Res> {
  _$CoreEvent_ChannelCopyWithImpl(this._self, this._then);

  final CoreEvent_Channel _self;
  final $Res Function(CoreEvent_Channel) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? id = null,Object? posts = null,Object? atEnd = null,Object? atStart = null,}) {
  return _then(CoreEvent_Channel(
id: null == id ? _self.id : id // ignore: cast_nullable_to_non_nullable
as String,posts: null == posts ? _self.posts : posts // ignore: cast_nullable_to_non_nullable
as PostChanges,atEnd: null == atEnd ? _self.atEnd : atEnd // ignore: cast_nullable_to_non_nullable
as bool,atStart: null == atStart ? _self.atStart : atStart // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class CoreEvent_NotLoaded extends CoreEvent {
  const CoreEvent_NotLoaded({required this.channelId}): super._();
  

/// Channel id.
 final  String channelId;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_NotLoadedCopyWith<CoreEvent_NotLoaded> get copyWith => _$CoreEvent_NotLoadedCopyWithImpl<CoreEvent_NotLoaded>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_NotLoaded&&(identical(other.channelId, channelId) || other.channelId == channelId));
}


@override
int get hashCode {
    return Object.hash(runtimeType,channelId);
}

@override
String toString() {
    return 'CoreEvent.notLoaded(channelId: $channelId)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_NotLoadedCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_NotLoadedCopyWith(CoreEvent_NotLoaded value, $Res Function(CoreEvent_NotLoaded) _then) = _$CoreEvent_NotLoadedCopyWithImpl;
@useResult
$Res call({
 String channelId
});




}
/// @nodoc
class _$CoreEvent_NotLoadedCopyWithImpl<$Res>
    implements $CoreEvent_NotLoadedCopyWith<$Res> {
  _$CoreEvent_NotLoadedCopyWithImpl(this._self, this._then);

  final CoreEvent_NotLoaded _self;
  final $Res Function(CoreEvent_NotLoaded) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? channelId = null,}) {
  return _then(CoreEvent_NotLoaded(
channelId: null == channelId ? _self.channelId : channelId // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class CoreEvent_NotShown extends CoreEvent {
  const CoreEvent_NotShown({required this.channelId}): super._();
  

/// Its channel.
 final  String channelId;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_NotShownCopyWith<CoreEvent_NotShown> get copyWith => _$CoreEvent_NotShownCopyWithImpl<CoreEvent_NotShown>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_NotShown&&(identical(other.channelId, channelId) || other.channelId == channelId));
}


@override
int get hashCode {
    return Object.hash(runtimeType,channelId);
}

@override
String toString() {
    return 'CoreEvent.notShown(channelId: $channelId)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_NotShownCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_NotShownCopyWith(CoreEvent_NotShown value, $Res Function(CoreEvent_NotShown) _then) = _$CoreEvent_NotShownCopyWithImpl;
@useResult
$Res call({
 String channelId
});




}
/// @nodoc
class _$CoreEvent_NotShownCopyWithImpl<$Res>
    implements $CoreEvent_NotShownCopyWith<$Res> {
  _$CoreEvent_NotShownCopyWithImpl(this._self, this._then);

  final CoreEvent_NotShown _self;
  final $Res Function(CoreEvent_NotShown) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? channelId = null,}) {
  return _then(CoreEvent_NotShown(
channelId: null == channelId ? _self.channelId : channelId // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class CoreEvent_InThread extends CoreEvent {
  const CoreEvent_InThread({required this.postId, required this.rootId}): super._();
  

/// The message.
 final  String postId;
/// The thread's first message.
 final  String rootId;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_InThreadCopyWith<CoreEvent_InThread> get copyWith => _$CoreEvent_InThreadCopyWithImpl<CoreEvent_InThread>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_InThread&&(identical(other.postId, postId) || other.postId == postId)&&(identical(other.rootId, rootId) || other.rootId == rootId));
}


@override
int get hashCode {
    return Object.hash(runtimeType,postId,rootId);
}

@override
String toString() {
    return 'CoreEvent.inThread(postId: $postId, rootId: $rootId)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_InThreadCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_InThreadCopyWith(CoreEvent_InThread value, $Res Function(CoreEvent_InThread) _then) = _$CoreEvent_InThreadCopyWithImpl;
@useResult
$Res call({
 String postId, String rootId
});




}
/// @nodoc
class _$CoreEvent_InThreadCopyWithImpl<$Res>
    implements $CoreEvent_InThreadCopyWith<$Res> {
  _$CoreEvent_InThreadCopyWithImpl(this._self, this._then);

  final CoreEvent_InThread _self;
  final $Res Function(CoreEvent_InThread) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? postId = null,Object? rootId = null,}) {
  return _then(CoreEvent_InThread(
postId: null == postId ? _self.postId : postId // ignore: cast_nullable_to_non_nullable
as String,rootId: null == rootId ? _self.rootId : rootId // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class CoreEvent_Linked extends CoreEvent {
  const CoreEvent_Linked({required this.url, required this.place}): super._();
  

/// The link.
 final  String url;
/// Where it goes.
 final  LinkPlace place;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_LinkedCopyWith<CoreEvent_Linked> get copyWith => _$CoreEvent_LinkedCopyWithImpl<CoreEvent_Linked>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Linked&&(identical(other.url, url) || other.url == url)&&(identical(other.place, place) || other.place == place));
}


@override
int get hashCode {
    return Object.hash(runtimeType,url,place);
}

@override
String toString() {
    return 'CoreEvent.linked(url: $url, place: $place)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_LinkedCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_LinkedCopyWith(CoreEvent_Linked value, $Res Function(CoreEvent_Linked) _then) = _$CoreEvent_LinkedCopyWithImpl;
@useResult
$Res call({
 String url, LinkPlace place
});


$LinkPlaceCopyWith<$Res> get place;

}
/// @nodoc
class _$CoreEvent_LinkedCopyWithImpl<$Res>
    implements $CoreEvent_LinkedCopyWith<$Res> {
  _$CoreEvent_LinkedCopyWithImpl(this._self, this._then);

  final CoreEvent_Linked _self;
  final $Res Function(CoreEvent_Linked) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? url = null,Object? place = null,}) {
  return _then(CoreEvent_Linked(
url: null == url ? _self.url : url // ignore: cast_nullable_to_non_nullable
as String,place: null == place ? _self.place : place // ignore: cast_nullable_to_non_nullable
as LinkPlace,
  ));
}

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@override
@pragma('vm:prefer-inline')
$LinkPlaceCopyWith<$Res> get place {
  
  return $LinkPlaceCopyWith<$Res>(_self.place, (value) {
    return _then(_self.copyWith(place: value));
  });
}
}

/// @nodoc


class CoreEvent_ActionDone extends CoreEvent {
  const CoreEvent_ActionDone({required this.postId, required this.actionId}): super._();
  

/// The message.
 final  String postId;
/// The button or the menu.
 final  String actionId;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_ActionDoneCopyWith<CoreEvent_ActionDone> get copyWith => _$CoreEvent_ActionDoneCopyWithImpl<CoreEvent_ActionDone>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_ActionDone&&(identical(other.postId, postId) || other.postId == postId)&&(identical(other.actionId, actionId) || other.actionId == actionId));
}


@override
int get hashCode {
    return Object.hash(runtimeType,postId,actionId);
}

@override
String toString() {
    return 'CoreEvent.actionDone(postId: $postId, actionId: $actionId)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_ActionDoneCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_ActionDoneCopyWith(CoreEvent_ActionDone value, $Res Function(CoreEvent_ActionDone) _then) = _$CoreEvent_ActionDoneCopyWithImpl;
@useResult
$Res call({
 String postId, String actionId
});




}
/// @nodoc
class _$CoreEvent_ActionDoneCopyWithImpl<$Res>
    implements $CoreEvent_ActionDoneCopyWith<$Res> {
  _$CoreEvent_ActionDoneCopyWithImpl(this._self, this._then);

  final CoreEvent_ActionDone _self;
  final $Res Function(CoreEvent_ActionDone) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? postId = null,Object? actionId = null,}) {
  return _then(CoreEvent_ActionDone(
postId: null == postId ? _self.postId : postId // ignore: cast_nullable_to_non_nullable
as String,actionId: null == actionId ? _self.actionId : actionId // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class CoreEvent_Form extends CoreEvent {
  const CoreEvent_Form({required this.form}): super._();
  

/// The form.
 final  Form form;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_FormCopyWith<CoreEvent_Form> get copyWith => _$CoreEvent_FormCopyWithImpl<CoreEvent_Form>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Form&&(identical(other.form, form) || other.form == form));
}


@override
int get hashCode {
    return Object.hash(runtimeType,form);
}

@override
String toString() {
    return 'CoreEvent.form(form: $form)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_FormCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_FormCopyWith(CoreEvent_Form value, $Res Function(CoreEvent_Form) _then) = _$CoreEvent_FormCopyWithImpl;
@useResult
$Res call({
 Form form
});




}
/// @nodoc
class _$CoreEvent_FormCopyWithImpl<$Res>
    implements $CoreEvent_FormCopyWith<$Res> {
  _$CoreEvent_FormCopyWithImpl(this._self, this._then);

  final CoreEvent_Form _self;
  final $Res Function(CoreEvent_Form) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? form = null,}) {
  return _then(CoreEvent_Form(
form: null == form ? _self.form : form // ignore: cast_nullable_to_non_nullable
as Form,
  ));
}


}

/// @nodoc


class CoreEvent_FormAnswered extends CoreEvent {
  const CoreEvent_FormAnswered({required this.number, required this.done, required  List<FormProblem> problems}): _problems = problems,super._();
  

/// The form.
 final  int number;
/// It is done, so the form closes.
 final  bool done;
/// What is wrong with it.
 final  List<FormProblem> _problems;
/// What is wrong with it.
 List<FormProblem> get problems {
  if (_problems is EqualUnmodifiableListView) return _problems;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_problems);
}


/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_FormAnsweredCopyWith<CoreEvent_FormAnswered> get copyWith => _$CoreEvent_FormAnsweredCopyWithImpl<CoreEvent_FormAnswered>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_FormAnswered&&(identical(other.number, number) || other.number == number)&&(identical(other.done, done) || other.done == done)&&const DeepCollectionEquality().equals(other.problems, _problems));
}


@override
int get hashCode {
    return Object.hash(runtimeType,number,done,const DeepCollectionEquality().hash(_problems));
}

@override
String toString() {
    return 'CoreEvent.formAnswered(number: $number, done: $done, problems: $problems)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_FormAnsweredCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_FormAnsweredCopyWith(CoreEvent_FormAnswered value, $Res Function(CoreEvent_FormAnswered) _then) = _$CoreEvent_FormAnsweredCopyWithImpl;
@useResult
$Res call({
 int number, bool done, List<FormProblem> problems
});




}
/// @nodoc
class _$CoreEvent_FormAnsweredCopyWithImpl<$Res>
    implements $CoreEvent_FormAnsweredCopyWith<$Res> {
  _$CoreEvent_FormAnsweredCopyWithImpl(this._self, this._then);

  final CoreEvent_FormAnswered _self;
  final $Res Function(CoreEvent_FormAnswered) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? number = null,Object? done = null,Object? problems = null,}) {
  return _then(CoreEvent_FormAnswered(
number: null == number ? _self.number : number // ignore: cast_nullable_to_non_nullable
as int,done: null == done ? _self.done : done // ignore: cast_nullable_to_non_nullable
as bool,problems: null == problems ? _self._problems : problems // ignore: cast_nullable_to_non_nullable
as List<FormProblem>,
  ));
}


}

/// @nodoc


class CoreEvent_FormChoices extends CoreEvent {
  const CoreEvent_FormChoices({required this.number, required this.name, required this.typed, required  List<Choice> choices}): _choices = choices,super._();
  

/// The form.
 final  int number;
/// The field.
 final  String name;
/// What had been typed.
 final  String typed;
/// The choices.
 final  List<Choice> _choices;
/// The choices.
 List<Choice> get choices {
  if (_choices is EqualUnmodifiableListView) return _choices;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_choices);
}


/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_FormChoicesCopyWith<CoreEvent_FormChoices> get copyWith => _$CoreEvent_FormChoicesCopyWithImpl<CoreEvent_FormChoices>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_FormChoices&&(identical(other.number, number) || other.number == number)&&(identical(other.name, name) || other.name == name)&&(identical(other.typed, typed) || other.typed == typed)&&const DeepCollectionEquality().equals(other.choices, _choices));
}


@override
int get hashCode {
    return Object.hash(runtimeType,number,name,typed,const DeepCollectionEquality().hash(_choices));
}

@override
String toString() {
    return 'CoreEvent.formChoices(number: $number, name: $name, typed: $typed, choices: $choices)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_FormChoicesCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_FormChoicesCopyWith(CoreEvent_FormChoices value, $Res Function(CoreEvent_FormChoices) _then) = _$CoreEvent_FormChoicesCopyWithImpl;
@useResult
$Res call({
 int number, String name, String typed, List<Choice> choices
});




}
/// @nodoc
class _$CoreEvent_FormChoicesCopyWithImpl<$Res>
    implements $CoreEvent_FormChoicesCopyWith<$Res> {
  _$CoreEvent_FormChoicesCopyWithImpl(this._self, this._then);

  final CoreEvent_FormChoices _self;
  final $Res Function(CoreEvent_FormChoices) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? number = null,Object? name = null,Object? typed = null,Object? choices = null,}) {
  return _then(CoreEvent_FormChoices(
number: null == number ? _self.number : number // ignore: cast_nullable_to_non_nullable
as int,name: null == name ? _self.name : name // ignore: cast_nullable_to_non_nullable
as String,typed: null == typed ? _self.typed : typed // ignore: cast_nullable_to_non_nullable
as String,choices: null == choices ? _self._choices : choices // ignore: cast_nullable_to_non_nullable
as List<Choice>,
  ));
}


}

/// @nodoc


class CoreEvent_Commands extends CoreEvent {
  const CoreEvent_Commands({required this.channelId, required this.rootId, required this.text, required  List<CommandRow> rows}): _rows = rows,super._();
  

/// The channel.
 final  String channelId;
/// The thread, or empty.
 final  String rootId;
/// What was in the box.
 final  String text;
/// The commands.
 final  List<CommandRow> _rows;
/// The commands.
 List<CommandRow> get rows {
  if (_rows is EqualUnmodifiableListView) return _rows;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_rows);
}


/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_CommandsCopyWith<CoreEvent_Commands> get copyWith => _$CoreEvent_CommandsCopyWithImpl<CoreEvent_Commands>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Commands&&(identical(other.channelId, channelId) || other.channelId == channelId)&&(identical(other.rootId, rootId) || other.rootId == rootId)&&(identical(other.text, text) || other.text == text)&&const DeepCollectionEquality().equals(other.rows, _rows));
}


@override
int get hashCode {
    return Object.hash(runtimeType,channelId,rootId,text,const DeepCollectionEquality().hash(_rows));
}

@override
String toString() {
    return 'CoreEvent.commands(channelId: $channelId, rootId: $rootId, text: $text, rows: $rows)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_CommandsCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_CommandsCopyWith(CoreEvent_Commands value, $Res Function(CoreEvent_Commands) _then) = _$CoreEvent_CommandsCopyWithImpl;
@useResult
$Res call({
 String channelId, String rootId, String text, List<CommandRow> rows
});




}
/// @nodoc
class _$CoreEvent_CommandsCopyWithImpl<$Res>
    implements $CoreEvent_CommandsCopyWith<$Res> {
  _$CoreEvent_CommandsCopyWithImpl(this._self, this._then);

  final CoreEvent_Commands _self;
  final $Res Function(CoreEvent_Commands) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? channelId = null,Object? rootId = null,Object? text = null,Object? rows = null,}) {
  return _then(CoreEvent_Commands(
channelId: null == channelId ? _self.channelId : channelId // ignore: cast_nullable_to_non_nullable
as String,rootId: null == rootId ? _self.rootId : rootId // ignore: cast_nullable_to_non_nullable
as String,text: null == text ? _self.text : text // ignore: cast_nullable_to_non_nullable
as String,rows: null == rows ? _self._rows : rows // ignore: cast_nullable_to_non_nullable
as List<CommandRow>,
  ));
}


}

/// @nodoc


class CoreEvent_Suggestions extends CoreEvent {
  const CoreEvent_Suggestions({required this.channelId, required this.rootId, required this.before, required  List<Suggestion> rows}): _rows = rows,super._();
  

/// The channel.
 final  String channelId;
/// The thread, or empty.
 final  String rootId;
/// What was in the box up to the cursor.
 final  String before;
/// The suggestions.
 final  List<Suggestion> _rows;
/// The suggestions.
 List<Suggestion> get rows {
  if (_rows is EqualUnmodifiableListView) return _rows;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_rows);
}


/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_SuggestionsCopyWith<CoreEvent_Suggestions> get copyWith => _$CoreEvent_SuggestionsCopyWithImpl<CoreEvent_Suggestions>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Suggestions&&(identical(other.channelId, channelId) || other.channelId == channelId)&&(identical(other.rootId, rootId) || other.rootId == rootId)&&(identical(other.before, before) || other.before == before)&&const DeepCollectionEquality().equals(other.rows, _rows));
}


@override
int get hashCode {
    return Object.hash(runtimeType,channelId,rootId,before,const DeepCollectionEquality().hash(_rows));
}

@override
String toString() {
    return 'CoreEvent.suggestions(channelId: $channelId, rootId: $rootId, before: $before, rows: $rows)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_SuggestionsCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_SuggestionsCopyWith(CoreEvent_Suggestions value, $Res Function(CoreEvent_Suggestions) _then) = _$CoreEvent_SuggestionsCopyWithImpl;
@useResult
$Res call({
 String channelId, String rootId, String before, List<Suggestion> rows
});




}
/// @nodoc
class _$CoreEvent_SuggestionsCopyWithImpl<$Res>
    implements $CoreEvent_SuggestionsCopyWith<$Res> {
  _$CoreEvent_SuggestionsCopyWithImpl(this._self, this._then);

  final CoreEvent_Suggestions _self;
  final $Res Function(CoreEvent_Suggestions) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? channelId = null,Object? rootId = null,Object? before = null,Object? rows = null,}) {
  return _then(CoreEvent_Suggestions(
channelId: null == channelId ? _self.channelId : channelId // ignore: cast_nullable_to_non_nullable
as String,rootId: null == rootId ? _self.rootId : rootId // ignore: cast_nullable_to_non_nullable
as String,before: null == before ? _self.before : before // ignore: cast_nullable_to_non_nullable
as String,rows: null == rows ? _self._rows : rows // ignore: cast_nullable_to_non_nullable
as List<Suggestion>,
  ));
}


}

/// @nodoc


class CoreEvent_Gifs extends CoreEvent {
  const CoreEvent_Gifs({required this.query, required this.offset, required  List<GifChoice> rows, this.next, required this.failed}): _rows = rows,super._();
  

/// What was searched for, or empty for what is popular.
 final  String query;
/// Where these start.
 final  int offset;
/// The GIFs.
 final  List<GifChoice> _rows;
/// The GIFs.
 List<GifChoice> get rows {
  if (_rows is EqualUnmodifiableListView) return _rows;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_rows);
}

/// Where the next ones start, if there are more.
 final  int? next;
/// They could not be loaded.
 final  bool failed;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_GifsCopyWith<CoreEvent_Gifs> get copyWith => _$CoreEvent_GifsCopyWithImpl<CoreEvent_Gifs>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Gifs&&(identical(other.query, query) || other.query == query)&&(identical(other.offset, offset) || other.offset == offset)&&const DeepCollectionEquality().equals(other.rows, _rows)&&(identical(other.next, next) || other.next == next)&&(identical(other.failed, failed) || other.failed == failed));
}


@override
int get hashCode {
    return Object.hash(runtimeType,query,offset,const DeepCollectionEquality().hash(_rows),next,failed);
}

@override
String toString() {
    return 'CoreEvent.gifs(query: $query, offset: $offset, rows: $rows, next: $next, failed: $failed)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_GifsCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_GifsCopyWith(CoreEvent_Gifs value, $Res Function(CoreEvent_Gifs) _then) = _$CoreEvent_GifsCopyWithImpl;
@useResult
$Res call({
 String query, int offset, List<GifChoice> rows, int? next, bool failed
});




}
/// @nodoc
class _$CoreEvent_GifsCopyWithImpl<$Res>
    implements $CoreEvent_GifsCopyWith<$Res> {
  _$CoreEvent_GifsCopyWithImpl(this._self, this._then);

  final CoreEvent_Gifs _self;
  final $Res Function(CoreEvent_Gifs) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? query = null,Object? offset = null,Object? rows = null,Object? next = freezed,Object? failed = null,}) {
  return _then(CoreEvent_Gifs(
query: null == query ? _self.query : query // ignore: cast_nullable_to_non_nullable
as String,offset: null == offset ? _self.offset : offset // ignore: cast_nullable_to_non_nullable
as int,rows: null == rows ? _self._rows : rows // ignore: cast_nullable_to_non_nullable
as List<GifChoice>,next: freezed == next ? _self.next : next // ignore: cast_nullable_to_non_nullable
as int?,failed: null == failed ? _self.failed : failed // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class CoreEvent_CommandRan extends CoreEvent {
  const CoreEvent_CommandRan({required this.channelId, required this.rootId, this.problem, required this.goto}): super._();
  

/// The channel.
 final  String channelId;
/// The thread, or empty.
 final  String rootId;
/// Why not, in the server's words.
 final  String? problem;
/// A link to follow now, or empty.
 final  String goto;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_CommandRanCopyWith<CoreEvent_CommandRan> get copyWith => _$CoreEvent_CommandRanCopyWithImpl<CoreEvent_CommandRan>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_CommandRan&&(identical(other.channelId, channelId) || other.channelId == channelId)&&(identical(other.rootId, rootId) || other.rootId == rootId)&&(identical(other.problem, problem) || other.problem == problem)&&(identical(other.goto, goto) || other.goto == goto));
}


@override
int get hashCode {
    return Object.hash(runtimeType,channelId,rootId,problem,goto);
}

@override
String toString() {
    return 'CoreEvent.commandRan(channelId: $channelId, rootId: $rootId, problem: $problem, goto: $goto)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_CommandRanCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_CommandRanCopyWith(CoreEvent_CommandRan value, $Res Function(CoreEvent_CommandRan) _then) = _$CoreEvent_CommandRanCopyWithImpl;
@useResult
$Res call({
 String channelId, String rootId, String? problem, String goto
});




}
/// @nodoc
class _$CoreEvent_CommandRanCopyWithImpl<$Res>
    implements $CoreEvent_CommandRanCopyWith<$Res> {
  _$CoreEvent_CommandRanCopyWithImpl(this._self, this._then);

  final CoreEvent_CommandRan _self;
  final $Res Function(CoreEvent_CommandRan) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? channelId = null,Object? rootId = null,Object? problem = freezed,Object? goto = null,}) {
  return _then(CoreEvent_CommandRan(
channelId: null == channelId ? _self.channelId : channelId // ignore: cast_nullable_to_non_nullable
as String,rootId: null == rootId ? _self.rootId : rootId // ignore: cast_nullable_to_non_nullable
as String,problem: freezed == problem ? _self.problem : problem // ignore: cast_nullable_to_non_nullable
as String?,goto: null == goto ? _self.goto : goto // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class CoreEvent_Found extends CoreEvent {
  const CoreEvent_Found({required this.terms, required  List<ActivityRow> rows, required  List<FoundFile> files, required this.pages, required this.more, required this.moreFailed, this.problem, required this.reach}): _rows = rows,_files = files,super._();
  

/// What was searched for.
 final  String terms;
/// The messages, newest first, with every page asked for so far.
 final  List<ActivityRow> _rows;
/// The messages, newest first, with every page asked for so far.
 List<ActivityRow> get rows {
  if (_rows is EqualUnmodifiableListView) return _rows;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_rows);
}

/// The files with it in their name or text, newest first.
 final  List<FoundFile> _files;
/// The files with it in their name or text, newest first.
 List<FoundFile> get files {
  if (_files is EqualUnmodifiableListView) return _files;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_files);
}

/// How many pages those are.
 final  int pages;
/// There are more pages.
 final  bool more;
/// The next page could not be loaded.
 final  bool moreFailed;
/// Why there is nothing, when the search did not work.
 final  String? problem;
/// Where these are from.
 final  SearchReach reach;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_FoundCopyWith<CoreEvent_Found> get copyWith => _$CoreEvent_FoundCopyWithImpl<CoreEvent_Found>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Found&&(identical(other.terms, terms) || other.terms == terms)&&const DeepCollectionEquality().equals(other.rows, _rows)&&const DeepCollectionEquality().equals(other.files, _files)&&(identical(other.pages, pages) || other.pages == pages)&&(identical(other.more, more) || other.more == more)&&(identical(other.moreFailed, moreFailed) || other.moreFailed == moreFailed)&&(identical(other.problem, problem) || other.problem == problem)&&(identical(other.reach, reach) || other.reach == reach));
}


@override
int get hashCode {
    return Object.hash(runtimeType,terms,const DeepCollectionEquality().hash(_rows),const DeepCollectionEquality().hash(_files),pages,more,moreFailed,problem,reach);
}

@override
String toString() {
    return 'CoreEvent.found(terms: $terms, rows: $rows, files: $files, pages: $pages, more: $more, moreFailed: $moreFailed, problem: $problem, reach: $reach)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_FoundCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_FoundCopyWith(CoreEvent_Found value, $Res Function(CoreEvent_Found) _then) = _$CoreEvent_FoundCopyWithImpl;
@useResult
$Res call({
 String terms, List<ActivityRow> rows, List<FoundFile> files, int pages, bool more, bool moreFailed, String? problem, SearchReach reach
});




}
/// @nodoc
class _$CoreEvent_FoundCopyWithImpl<$Res>
    implements $CoreEvent_FoundCopyWith<$Res> {
  _$CoreEvent_FoundCopyWithImpl(this._self, this._then);

  final CoreEvent_Found _self;
  final $Res Function(CoreEvent_Found) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? terms = null,Object? rows = null,Object? files = null,Object? pages = null,Object? more = null,Object? moreFailed = null,Object? problem = freezed,Object? reach = null,}) {
  return _then(CoreEvent_Found(
terms: null == terms ? _self.terms : terms // ignore: cast_nullable_to_non_nullable
as String,rows: null == rows ? _self._rows : rows // ignore: cast_nullable_to_non_nullable
as List<ActivityRow>,files: null == files ? _self._files : files // ignore: cast_nullable_to_non_nullable
as List<FoundFile>,pages: null == pages ? _self.pages : pages // ignore: cast_nullable_to_non_nullable
as int,more: null == more ? _self.more : more // ignore: cast_nullable_to_non_nullable
as bool,moreFailed: null == moreFailed ? _self.moreFailed : moreFailed // ignore: cast_nullable_to_non_nullable
as bool,problem: freezed == problem ? _self.problem : problem // ignore: cast_nullable_to_non_nullable
as String?,reach: null == reach ? _self.reach : reach // ignore: cast_nullable_to_non_nullable
as SearchReach,
  ));
}


}

/// @nodoc


class CoreEvent_Saved extends CoreEvent {
  const CoreEvent_Saved({required  List<ActivityRow> rows}): _rows = rows,super._();
  

/// The messages.
 final  List<ActivityRow> _rows;
/// The messages.
 List<ActivityRow> get rows {
  if (_rows is EqualUnmodifiableListView) return _rows;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_rows);
}


/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_SavedCopyWith<CoreEvent_Saved> get copyWith => _$CoreEvent_SavedCopyWithImpl<CoreEvent_Saved>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Saved&&const DeepCollectionEquality().equals(other.rows, _rows));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_rows));
}

@override
String toString() {
    return 'CoreEvent.saved(rows: $rows)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_SavedCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_SavedCopyWith(CoreEvent_Saved value, $Res Function(CoreEvent_Saved) _then) = _$CoreEvent_SavedCopyWithImpl;
@useResult
$Res call({
 List<ActivityRow> rows
});




}
/// @nodoc
class _$CoreEvent_SavedCopyWithImpl<$Res>
    implements $CoreEvent_SavedCopyWith<$Res> {
  _$CoreEvent_SavedCopyWithImpl(this._self, this._then);

  final CoreEvent_Saved _self;
  final $Res Function(CoreEvent_Saved) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? rows = null,}) {
  return _then(CoreEvent_Saved(
rows: null == rows ? _self._rows : rows // ignore: cast_nullable_to_non_nullable
as List<ActivityRow>,
  ));
}


}

/// @nodoc


class CoreEvent_Thread extends CoreEvent {
  const CoreEvent_Thread({required this.rootId, required this.posts, required this.older, required this.olderFailed}): super._();
  

/// The first message's id.
 final  String rootId;
/// The messages.
 final  PostChanges posts;
/// There are older replies, which `load_older_replies` brings.
 final  bool older;
/// They could not be loaded.
 final  bool olderFailed;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_ThreadCopyWith<CoreEvent_Thread> get copyWith => _$CoreEvent_ThreadCopyWithImpl<CoreEvent_Thread>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Thread&&(identical(other.rootId, rootId) || other.rootId == rootId)&&(identical(other.posts, posts) || other.posts == posts)&&(identical(other.older, older) || other.older == older)&&(identical(other.olderFailed, olderFailed) || other.olderFailed == olderFailed));
}


@override
int get hashCode {
    return Object.hash(runtimeType,rootId,posts,older,olderFailed);
}

@override
String toString() {
    return 'CoreEvent.thread(rootId: $rootId, posts: $posts, older: $older, olderFailed: $olderFailed)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_ThreadCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_ThreadCopyWith(CoreEvent_Thread value, $Res Function(CoreEvent_Thread) _then) = _$CoreEvent_ThreadCopyWithImpl;
@useResult
$Res call({
 String rootId, PostChanges posts, bool older, bool olderFailed
});




}
/// @nodoc
class _$CoreEvent_ThreadCopyWithImpl<$Res>
    implements $CoreEvent_ThreadCopyWith<$Res> {
  _$CoreEvent_ThreadCopyWithImpl(this._self, this._then);

  final CoreEvent_Thread _self;
  final $Res Function(CoreEvent_Thread) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? rootId = null,Object? posts = null,Object? older = null,Object? olderFailed = null,}) {
  return _then(CoreEvent_Thread(
rootId: null == rootId ? _self.rootId : rootId // ignore: cast_nullable_to_non_nullable
as String,posts: null == posts ? _self.posts : posts // ignore: cast_nullable_to_non_nullable
as PostChanges,older: null == older ? _self.older : older // ignore: cast_nullable_to_non_nullable
as bool,olderFailed: null == olderFailed ? _self.olderFailed : olderFailed // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class CoreEvent_Activity extends CoreEvent {
  const CoreEvent_Activity({required  List<ActivityRow> rows, required this.mentions, this.mentionsFrom, required this.mentionsFailed, this.allFrom, required this.threads, required this.older, required this.olderFailed}): _rows = rows,super._();
  

/// Mentions of the user and threads they follow, newest first.
 final  List<ActivityRow> _rows;
/// Mentions of the user and threads they follow, newest first.
 List<ActivityRow> get rows {
  if (_rows is EqualUnmodifiableListView) return _rows;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_rows);
}

/// How many unread messages in them mention the user.
 final  int mentions;
/// There are mentions older than this moment, in milliseconds since
/// 1970. `load_older_mentions` adds some.
 final  PlatformInt64? mentionsFrom;
/// They could not be loaded.
 final  bool mentionsFailed;
/// Between mentions and threads together, nothing is missing until
/// this moment.
 final  PlatformInt64? allFrom;
/// How many followed threads have unread replies.
 final  int threads;
/// The user follows older threads too. `load_older_threads` adds some.
 final  bool older;
/// They could not be loaded.
 final  bool olderFailed;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_ActivityCopyWith<CoreEvent_Activity> get copyWith => _$CoreEvent_ActivityCopyWithImpl<CoreEvent_Activity>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Activity&&const DeepCollectionEquality().equals(other.rows, _rows)&&(identical(other.mentions, mentions) || other.mentions == mentions)&&(identical(other.mentionsFrom, mentionsFrom) || other.mentionsFrom == mentionsFrom)&&(identical(other.mentionsFailed, mentionsFailed) || other.mentionsFailed == mentionsFailed)&&(identical(other.allFrom, allFrom) || other.allFrom == allFrom)&&(identical(other.threads, threads) || other.threads == threads)&&(identical(other.older, older) || other.older == older)&&(identical(other.olderFailed, olderFailed) || other.olderFailed == olderFailed));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_rows),mentions,mentionsFrom,mentionsFailed,allFrom,threads,older,olderFailed);
}

@override
String toString() {
    return 'CoreEvent.activity(rows: $rows, mentions: $mentions, mentionsFrom: $mentionsFrom, mentionsFailed: $mentionsFailed, allFrom: $allFrom, threads: $threads, older: $older, olderFailed: $olderFailed)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_ActivityCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_ActivityCopyWith(CoreEvent_Activity value, $Res Function(CoreEvent_Activity) _then) = _$CoreEvent_ActivityCopyWithImpl;
@useResult
$Res call({
 List<ActivityRow> rows, int mentions, PlatformInt64? mentionsFrom, bool mentionsFailed, PlatformInt64? allFrom, int threads, bool older, bool olderFailed
});




}
/// @nodoc
class _$CoreEvent_ActivityCopyWithImpl<$Res>
    implements $CoreEvent_ActivityCopyWith<$Res> {
  _$CoreEvent_ActivityCopyWithImpl(this._self, this._then);

  final CoreEvent_Activity _self;
  final $Res Function(CoreEvent_Activity) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? rows = null,Object? mentions = null,Object? mentionsFrom = freezed,Object? mentionsFailed = null,Object? allFrom = freezed,Object? threads = null,Object? older = null,Object? olderFailed = null,}) {
  return _then(CoreEvent_Activity(
rows: null == rows ? _self._rows : rows // ignore: cast_nullable_to_non_nullable
as List<ActivityRow>,mentions: null == mentions ? _self.mentions : mentions // ignore: cast_nullable_to_non_nullable
as int,mentionsFrom: freezed == mentionsFrom ? _self.mentionsFrom : mentionsFrom // ignore: cast_nullable_to_non_nullable
as PlatformInt64?,mentionsFailed: null == mentionsFailed ? _self.mentionsFailed : mentionsFailed // ignore: cast_nullable_to_non_nullable
as bool,allFrom: freezed == allFrom ? _self.allFrom : allFrom // ignore: cast_nullable_to_non_nullable
as PlatformInt64?,threads: null == threads ? _self.threads : threads // ignore: cast_nullable_to_non_nullable
as int,older: null == older ? _self.older : older // ignore: cast_nullable_to_non_nullable
as bool,olderFailed: null == olderFailed ? _self.olderFailed : olderFailed // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class CoreEvent_Drafts extends CoreEvent {
  const CoreEvent_Drafts({required  List<DraftRow> rows}): _rows = rows,super._();
  

/// The drafts.
 final  List<DraftRow> _rows;
/// The drafts.
 List<DraftRow> get rows {
  if (_rows is EqualUnmodifiableListView) return _rows;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_rows);
}


/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_DraftsCopyWith<CoreEvent_Drafts> get copyWith => _$CoreEvent_DraftsCopyWithImpl<CoreEvent_Drafts>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Drafts&&const DeepCollectionEquality().equals(other.rows, _rows));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_rows));
}

@override
String toString() {
    return 'CoreEvent.drafts(rows: $rows)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_DraftsCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_DraftsCopyWith(CoreEvent_Drafts value, $Res Function(CoreEvent_Drafts) _then) = _$CoreEvent_DraftsCopyWithImpl;
@useResult
$Res call({
 List<DraftRow> rows
});




}
/// @nodoc
class _$CoreEvent_DraftsCopyWithImpl<$Res>
    implements $CoreEvent_DraftsCopyWith<$Res> {
  _$CoreEvent_DraftsCopyWithImpl(this._self, this._then);

  final CoreEvent_Drafts _self;
  final $Res Function(CoreEvent_Drafts) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? rows = null,}) {
  return _then(CoreEvent_Drafts(
rows: null == rows ? _self._rows : rows // ignore: cast_nullable_to_non_nullable
as List<DraftRow>,
  ));
}


}

/// @nodoc


class CoreEvent_Scheduled extends CoreEvent {
  const CoreEvent_Scheduled({required  List<ScheduledRow> rows}): _rows = rows,super._();
  

/// The messages.
 final  List<ScheduledRow> _rows;
/// The messages.
 List<ScheduledRow> get rows {
  if (_rows is EqualUnmodifiableListView) return _rows;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_rows);
}


/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_ScheduledCopyWith<CoreEvent_Scheduled> get copyWith => _$CoreEvent_ScheduledCopyWithImpl<CoreEvent_Scheduled>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Scheduled&&const DeepCollectionEquality().equals(other.rows, _rows));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_rows));
}

@override
String toString() {
    return 'CoreEvent.scheduled(rows: $rows)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_ScheduledCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_ScheduledCopyWith(CoreEvent_Scheduled value, $Res Function(CoreEvent_Scheduled) _then) = _$CoreEvent_ScheduledCopyWithImpl;
@useResult
$Res call({
 List<ScheduledRow> rows
});




}
/// @nodoc
class _$CoreEvent_ScheduledCopyWithImpl<$Res>
    implements $CoreEvent_ScheduledCopyWith<$Res> {
  _$CoreEvent_ScheduledCopyWithImpl(this._self, this._then);

  final CoreEvent_Scheduled _self;
  final $Res Function(CoreEvent_Scheduled) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? rows = null,}) {
  return _then(CoreEvent_Scheduled(
rows: null == rows ? _self._rows : rows // ignore: cast_nullable_to_non_nullable
as List<ScheduledRow>,
  ));
}


}

/// @nodoc


class CoreEvent_NotScheduled extends CoreEvent {
  const CoreEvent_NotScheduled({required this.message}): super._();
  

/// Why, in a sentence.
 final  String message;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_NotScheduledCopyWith<CoreEvent_NotScheduled> get copyWith => _$CoreEvent_NotScheduledCopyWithImpl<CoreEvent_NotScheduled>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_NotScheduled&&(identical(other.message, message) || other.message == message));
}


@override
int get hashCode {
    return Object.hash(runtimeType,message);
}

@override
String toString() {
    return 'CoreEvent.notScheduled(message: $message)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_NotScheduledCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_NotScheduledCopyWith(CoreEvent_NotScheduled value, $Res Function(CoreEvent_NotScheduled) _then) = _$CoreEvent_NotScheduledCopyWithImpl;
@useResult
$Res call({
 String message
});




}
/// @nodoc
class _$CoreEvent_NotScheduledCopyWithImpl<$Res>
    implements $CoreEvent_NotScheduledCopyWith<$Res> {
  _$CoreEvent_NotScheduledCopyWithImpl(this._self, this._then);

  final CoreEvent_NotScheduled _self;
  final $Res Function(CoreEvent_NotScheduled) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? message = null,}) {
  return _then(CoreEvent_NotScheduled(
message: null == message ? _self.message : message // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class CoreEvent_People extends CoreEvent {
  const CoreEvent_People({required  List<PersonRow> rows}): _rows = rows,super._();
  

/// Everyone but the signed-in user.
 final  List<PersonRow> _rows;
/// Everyone but the signed-in user.
 List<PersonRow> get rows {
  if (_rows is EqualUnmodifiableListView) return _rows;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_rows);
}


/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_PeopleCopyWith<CoreEvent_People> get copyWith => _$CoreEvent_PeopleCopyWithImpl<CoreEvent_People>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_People&&const DeepCollectionEquality().equals(other.rows, _rows));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_rows));
}

@override
String toString() {
    return 'CoreEvent.people(rows: $rows)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_PeopleCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_PeopleCopyWith(CoreEvent_People value, $Res Function(CoreEvent_People) _then) = _$CoreEvent_PeopleCopyWithImpl;
@useResult
$Res call({
 List<PersonRow> rows
});




}
/// @nodoc
class _$CoreEvent_PeopleCopyWithImpl<$Res>
    implements $CoreEvent_PeopleCopyWith<$Res> {
  _$CoreEvent_PeopleCopyWithImpl(this._self, this._then);

  final CoreEvent_People _self;
  final $Res Function(CoreEvent_People) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? rows = null,}) {
  return _then(CoreEvent_People(
rows: null == rows ? _self._rows : rows // ignore: cast_nullable_to_non_nullable
as List<PersonRow>,
  ));
}


}

/// @nodoc


class CoreEvent_Directory extends CoreEvent {
  const CoreEvent_Directory({required  List<OpenChannel> rows}): _rows = rows,super._();
  

/// The channels, with the archived ones the server lists.
 final  List<OpenChannel> _rows;
/// The channels, with the archived ones the server lists.
 List<OpenChannel> get rows {
  if (_rows is EqualUnmodifiableListView) return _rows;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_rows);
}


/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_DirectoryCopyWith<CoreEvent_Directory> get copyWith => _$CoreEvent_DirectoryCopyWithImpl<CoreEvent_Directory>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Directory&&const DeepCollectionEquality().equals(other.rows, _rows));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_rows));
}

@override
String toString() {
    return 'CoreEvent.directory(rows: $rows)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_DirectoryCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_DirectoryCopyWith(CoreEvent_Directory value, $Res Function(CoreEvent_Directory) _then) = _$CoreEvent_DirectoryCopyWithImpl;
@useResult
$Res call({
 List<OpenChannel> rows
});




}
/// @nodoc
class _$CoreEvent_DirectoryCopyWithImpl<$Res>
    implements $CoreEvent_DirectoryCopyWith<$Res> {
  _$CoreEvent_DirectoryCopyWithImpl(this._self, this._then);

  final CoreEvent_Directory _self;
  final $Res Function(CoreEvent_Directory) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? rows = null,}) {
  return _then(CoreEvent_Directory(
rows: null == rows ? _self._rows : rows // ignore: cast_nullable_to_non_nullable
as List<OpenChannel>,
  ));
}


}

/// @nodoc


class CoreEvent_Members extends CoreEvent {
  const CoreEvent_Members({required this.channelId, required  List<PersonRow> rows}): _rows = rows,super._();
  

/// The channel, the team or the group.
 final  String channelId;
/// Everyone in it, by name.
 final  List<PersonRow> _rows;
/// Everyone in it, by name.
 List<PersonRow> get rows {
  if (_rows is EqualUnmodifiableListView) return _rows;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_rows);
}


/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_MembersCopyWith<CoreEvent_Members> get copyWith => _$CoreEvent_MembersCopyWithImpl<CoreEvent_Members>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Members&&(identical(other.channelId, channelId) || other.channelId == channelId)&&const DeepCollectionEquality().equals(other.rows, _rows));
}


@override
int get hashCode {
    return Object.hash(runtimeType,channelId,const DeepCollectionEquality().hash(_rows));
}

@override
String toString() {
    return 'CoreEvent.members(channelId: $channelId, rows: $rows)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_MembersCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_MembersCopyWith(CoreEvent_Members value, $Res Function(CoreEvent_Members) _then) = _$CoreEvent_MembersCopyWithImpl;
@useResult
$Res call({
 String channelId, List<PersonRow> rows
});




}
/// @nodoc
class _$CoreEvent_MembersCopyWithImpl<$Res>
    implements $CoreEvent_MembersCopyWith<$Res> {
  _$CoreEvent_MembersCopyWithImpl(this._self, this._then);

  final CoreEvent_Members _self;
  final $Res Function(CoreEvent_Members) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? channelId = null,Object? rows = null,}) {
  return _then(CoreEvent_Members(
channelId: null == channelId ? _self.channelId : channelId // ignore: cast_nullable_to_non_nullable
as String,rows: null == rows ? _self._rows : rows // ignore: cast_nullable_to_non_nullable
as List<PersonRow>,
  ));
}


}

/// @nodoc


class CoreEvent_Addable extends CoreEvent {
  const CoreEvent_Addable({required this.channelId, required  List<PersonRow> rows}): _rows = rows,super._();
  

/// The channel.
 final  String channelId;
/// The people, by name.
 final  List<PersonRow> _rows;
/// The people, by name.
 List<PersonRow> get rows {
  if (_rows is EqualUnmodifiableListView) return _rows;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_rows);
}


/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_AddableCopyWith<CoreEvent_Addable> get copyWith => _$CoreEvent_AddableCopyWithImpl<CoreEvent_Addable>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Addable&&(identical(other.channelId, channelId) || other.channelId == channelId)&&const DeepCollectionEquality().equals(other.rows, _rows));
}


@override
int get hashCode {
    return Object.hash(runtimeType,channelId,const DeepCollectionEquality().hash(_rows));
}

@override
String toString() {
    return 'CoreEvent.addable(channelId: $channelId, rows: $rows)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_AddableCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_AddableCopyWith(CoreEvent_Addable value, $Res Function(CoreEvent_Addable) _then) = _$CoreEvent_AddableCopyWithImpl;
@useResult
$Res call({
 String channelId, List<PersonRow> rows
});




}
/// @nodoc
class _$CoreEvent_AddableCopyWithImpl<$Res>
    implements $CoreEvent_AddableCopyWith<$Res> {
  _$CoreEvent_AddableCopyWithImpl(this._self, this._then);

  final CoreEvent_Addable _self;
  final $Res Function(CoreEvent_Addable) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? channelId = null,Object? rows = null,}) {
  return _then(CoreEvent_Addable(
channelId: null == channelId ? _self.channelId : channelId // ignore: cast_nullable_to_non_nullable
as String,rows: null == rows ? _self._rows : rows // ignore: cast_nullable_to_non_nullable
as List<PersonRow>,
  ));
}


}

/// @nodoc


class CoreEvent_Groups extends CoreEvent {
  const CoreEvent_Groups({required  List<GroupRow> rows}): _rows = rows,super._();
  

/// The groups, by name.
 final  List<GroupRow> _rows;
/// The groups, by name.
 List<GroupRow> get rows {
  if (_rows is EqualUnmodifiableListView) return _rows;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_rows);
}


/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_GroupsCopyWith<CoreEvent_Groups> get copyWith => _$CoreEvent_GroupsCopyWithImpl<CoreEvent_Groups>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Groups&&const DeepCollectionEquality().equals(other.rows, _rows));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_rows));
}

@override
String toString() {
    return 'CoreEvent.groups(rows: $rows)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_GroupsCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_GroupsCopyWith(CoreEvent_Groups value, $Res Function(CoreEvent_Groups) _then) = _$CoreEvent_GroupsCopyWithImpl;
@useResult
$Res call({
 List<GroupRow> rows
});




}
/// @nodoc
class _$CoreEvent_GroupsCopyWithImpl<$Res>
    implements $CoreEvent_GroupsCopyWith<$Res> {
  _$CoreEvent_GroupsCopyWithImpl(this._self, this._then);

  final CoreEvent_Groups _self;
  final $Res Function(CoreEvent_Groups) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? rows = null,}) {
  return _then(CoreEvent_Groups(
rows: null == rows ? _self._rows : rows // ignore: cast_nullable_to_non_nullable
as List<GroupRow>,
  ));
}


}

/// @nodoc


class CoreEvent_Integrations extends CoreEvent {
  const CoreEvent_Integrations({required this.teamId, required  List<IntegrationList> lists, this.problem, this.made, required this.number}): _lists = lists,super._();
  

/// The team.
 final  String teamId;
/// The kinds the server has on.
 final  List<IntegrationList> _lists;
/// The kinds the server has on.
 List<IntegrationList> get lists {
  if (_lists is EqualUnmodifiableListView) return _lists;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_lists);
}

/// Why some of them did not load.
 final  String? problem;
/// What the change made, if anything. It is not sent again.
 final  IntegrationMade? made;
/// The number of the change it answers, or 0.
 final  int number;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_IntegrationsCopyWith<CoreEvent_Integrations> get copyWith => _$CoreEvent_IntegrationsCopyWithImpl<CoreEvent_Integrations>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Integrations&&(identical(other.teamId, teamId) || other.teamId == teamId)&&const DeepCollectionEquality().equals(other.lists, _lists)&&(identical(other.problem, problem) || other.problem == problem)&&(identical(other.made, made) || other.made == made)&&(identical(other.number, number) || other.number == number));
}


@override
int get hashCode {
    return Object.hash(runtimeType,teamId,const DeepCollectionEquality().hash(_lists),problem,made,number);
}

@override
String toString() {
    return 'CoreEvent.integrations(teamId: $teamId, lists: $lists, problem: $problem, made: $made, number: $number)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_IntegrationsCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_IntegrationsCopyWith(CoreEvent_Integrations value, $Res Function(CoreEvent_Integrations) _then) = _$CoreEvent_IntegrationsCopyWithImpl;
@useResult
$Res call({
 String teamId, List<IntegrationList> lists, String? problem, IntegrationMade? made, int number
});




}
/// @nodoc
class _$CoreEvent_IntegrationsCopyWithImpl<$Res>
    implements $CoreEvent_IntegrationsCopyWith<$Res> {
  _$CoreEvent_IntegrationsCopyWithImpl(this._self, this._then);

  final CoreEvent_Integrations _self;
  final $Res Function(CoreEvent_Integrations) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? teamId = null,Object? lists = null,Object? problem = freezed,Object? made = freezed,Object? number = null,}) {
  return _then(CoreEvent_Integrations(
teamId: null == teamId ? _self.teamId : teamId // ignore: cast_nullable_to_non_nullable
as String,lists: null == lists ? _self._lists : lists // ignore: cast_nullable_to_non_nullable
as List<IntegrationList>,problem: freezed == problem ? _self.problem : problem // ignore: cast_nullable_to_non_nullable
as String?,made: freezed == made ? _self.made : made // ignore: cast_nullable_to_non_nullable
as IntegrationMade?,number: null == number ? _self.number : number // ignore: cast_nullable_to_non_nullable
as int,
  ));
}


}

/// @nodoc


class CoreEvent_IntegrationNotChanged extends CoreEvent {
  const CoreEvent_IntegrationNotChanged({required this.number}): super._();
  

/// The change's number.
 final  int number;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_IntegrationNotChangedCopyWith<CoreEvent_IntegrationNotChanged> get copyWith => _$CoreEvent_IntegrationNotChangedCopyWithImpl<CoreEvent_IntegrationNotChanged>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_IntegrationNotChanged&&(identical(other.number, number) || other.number == number));
}


@override
int get hashCode {
    return Object.hash(runtimeType,number);
}

@override
String toString() {
    return 'CoreEvent.integrationNotChanged(number: $number)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_IntegrationNotChangedCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_IntegrationNotChangedCopyWith(CoreEvent_IntegrationNotChanged value, $Res Function(CoreEvent_IntegrationNotChanged) _then) = _$CoreEvent_IntegrationNotChangedCopyWithImpl;
@useResult
$Res call({
 int number
});




}
/// @nodoc
class _$CoreEvent_IntegrationNotChangedCopyWithImpl<$Res>
    implements $CoreEvent_IntegrationNotChangedCopyWith<$Res> {
  _$CoreEvent_IntegrationNotChangedCopyWithImpl(this._self, this._then);

  final CoreEvent_IntegrationNotChanged _self;
  final $Res Function(CoreEvent_IntegrationNotChanged) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? number = null,}) {
  return _then(CoreEvent_IntegrationNotChanged(
number: null == number ? _self.number : number // ignore: cast_nullable_to_non_nullable
as int,
  ));
}


}

/// @nodoc


class CoreEvent_JoinableTeams extends CoreEvent {
  const CoreEvent_JoinableTeams({required  List<JoinableTeam> rows}): _rows = rows,super._();
  

/// The teams, by name.
 final  List<JoinableTeam> _rows;
/// The teams, by name.
 List<JoinableTeam> get rows {
  if (_rows is EqualUnmodifiableListView) return _rows;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_rows);
}


/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_JoinableTeamsCopyWith<CoreEvent_JoinableTeams> get copyWith => _$CoreEvent_JoinableTeamsCopyWithImpl<CoreEvent_JoinableTeams>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_JoinableTeams&&const DeepCollectionEquality().equals(other.rows, _rows));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_rows));
}

@override
String toString() {
    return 'CoreEvent.joinableTeams(rows: $rows)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_JoinableTeamsCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_JoinableTeamsCopyWith(CoreEvent_JoinableTeams value, $Res Function(CoreEvent_JoinableTeams) _then) = _$CoreEvent_JoinableTeamsCopyWithImpl;
@useResult
$Res call({
 List<JoinableTeam> rows
});




}
/// @nodoc
class _$CoreEvent_JoinableTeamsCopyWithImpl<$Res>
    implements $CoreEvent_JoinableTeamsCopyWith<$Res> {
  _$CoreEvent_JoinableTeamsCopyWithImpl(this._self, this._then);

  final CoreEvent_JoinableTeams _self;
  final $Res Function(CoreEvent_JoinableTeams) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? rows = null,}) {
  return _then(CoreEvent_JoinableTeams(
rows: null == rows ? _self._rows : rows // ignore: cast_nullable_to_non_nullable
as List<JoinableTeam>,
  ));
}


}

/// @nodoc


class CoreEvent_TeamAbout extends CoreEvent {
  const CoreEvent_TeamAbout({required this.about}): super._();
  

/// The settings.
 final  TeamAbout about;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_TeamAboutCopyWith<CoreEvent_TeamAbout> get copyWith => _$CoreEvent_TeamAboutCopyWithImpl<CoreEvent_TeamAbout>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_TeamAbout&&(identical(other.about, about) || other.about == about));
}


@override
int get hashCode {
    return Object.hash(runtimeType,about);
}

@override
String toString() {
    return 'CoreEvent.teamAbout(about: $about)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_TeamAboutCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_TeamAboutCopyWith(CoreEvent_TeamAbout value, $Res Function(CoreEvent_TeamAbout) _then) = _$CoreEvent_TeamAboutCopyWithImpl;
@useResult
$Res call({
 TeamAbout about
});




}
/// @nodoc
class _$CoreEvent_TeamAboutCopyWithImpl<$Res>
    implements $CoreEvent_TeamAboutCopyWith<$Res> {
  _$CoreEvent_TeamAboutCopyWithImpl(this._self, this._then);

  final CoreEvent_TeamAbout _self;
  final $Res Function(CoreEvent_TeamAbout) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? about = null,}) {
  return _then(CoreEvent_TeamAbout(
about: null == about ? _self.about : about // ignore: cast_nullable_to_non_nullable
as TeamAbout,
  ));
}


}

/// @nodoc


class CoreEvent_TeamJoined extends CoreEvent {
  const CoreEvent_TeamJoined({required this.teamId}): super._();
  

/// The team.
 final  String teamId;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_TeamJoinedCopyWith<CoreEvent_TeamJoined> get copyWith => _$CoreEvent_TeamJoinedCopyWithImpl<CoreEvent_TeamJoined>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_TeamJoined&&(identical(other.teamId, teamId) || other.teamId == teamId));
}


@override
int get hashCode {
    return Object.hash(runtimeType,teamId);
}

@override
String toString() {
    return 'CoreEvent.teamJoined(teamId: $teamId)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_TeamJoinedCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_TeamJoinedCopyWith(CoreEvent_TeamJoined value, $Res Function(CoreEvent_TeamJoined) _then) = _$CoreEvent_TeamJoinedCopyWithImpl;
@useResult
$Res call({
 String teamId
});




}
/// @nodoc
class _$CoreEvent_TeamJoinedCopyWithImpl<$Res>
    implements $CoreEvent_TeamJoinedCopyWith<$Res> {
  _$CoreEvent_TeamJoinedCopyWithImpl(this._self, this._then);

  final CoreEvent_TeamJoined _self;
  final $Res Function(CoreEvent_TeamJoined) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? teamId = null,}) {
  return _then(CoreEvent_TeamJoined(
teamId: null == teamId ? _self.teamId : teamId // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class CoreEvent_Invitable extends CoreEvent {
  const CoreEvent_Invitable({required this.teamId, this.link, required this.byEmail, required this.guests, required  List<PersonRow> rows}): _rows = rows,super._();
  

/// The team.
 final  String teamId;
/// The link that lets anyone join it, unless the user may not have it.
 final  String? link;
/// People can be invited by email.
 final  bool byEmail;
/// They can be invited as guests too.
 final  bool guests;
/// The people on the server who are not in it, by name.
 final  List<PersonRow> _rows;
/// The people on the server who are not in it, by name.
 List<PersonRow> get rows {
  if (_rows is EqualUnmodifiableListView) return _rows;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_rows);
}


/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_InvitableCopyWith<CoreEvent_Invitable> get copyWith => _$CoreEvent_InvitableCopyWithImpl<CoreEvent_Invitable>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Invitable&&(identical(other.teamId, teamId) || other.teamId == teamId)&&(identical(other.link, link) || other.link == link)&&(identical(other.byEmail, byEmail) || other.byEmail == byEmail)&&(identical(other.guests, guests) || other.guests == guests)&&const DeepCollectionEquality().equals(other.rows, _rows));
}


@override
int get hashCode {
    return Object.hash(runtimeType,teamId,link,byEmail,guests,const DeepCollectionEquality().hash(_rows));
}

@override
String toString() {
    return 'CoreEvent.invitable(teamId: $teamId, link: $link, byEmail: $byEmail, guests: $guests, rows: $rows)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_InvitableCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_InvitableCopyWith(CoreEvent_Invitable value, $Res Function(CoreEvent_Invitable) _then) = _$CoreEvent_InvitableCopyWithImpl;
@useResult
$Res call({
 String teamId, String? link, bool byEmail, bool guests, List<PersonRow> rows
});




}
/// @nodoc
class _$CoreEvent_InvitableCopyWithImpl<$Res>
    implements $CoreEvent_InvitableCopyWith<$Res> {
  _$CoreEvent_InvitableCopyWithImpl(this._self, this._then);

  final CoreEvent_Invitable _self;
  final $Res Function(CoreEvent_Invitable) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? teamId = null,Object? link = freezed,Object? byEmail = null,Object? guests = null,Object? rows = null,}) {
  return _then(CoreEvent_Invitable(
teamId: null == teamId ? _self.teamId : teamId // ignore: cast_nullable_to_non_nullable
as String,link: freezed == link ? _self.link : link // ignore: cast_nullable_to_non_nullable
as String?,byEmail: null == byEmail ? _self.byEmail : byEmail // ignore: cast_nullable_to_non_nullable
as bool,guests: null == guests ? _self.guests : guests // ignore: cast_nullable_to_non_nullable
as bool,rows: null == rows ? _self._rows : rows // ignore: cast_nullable_to_non_nullable
as List<PersonRow>,
  ));
}


}

/// @nodoc


class CoreEvent_Invited extends CoreEvent {
  const CoreEvent_Invited({required this.sent, required  List<String> refused}): _refused = refused,super._();
  

/// How many are in the team or have an email.
 final  int sent;
/// Who is not, each with the server's reason.
 final  List<String> _refused;
/// Who is not, each with the server's reason.
 List<String> get refused {
  if (_refused is EqualUnmodifiableListView) return _refused;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_refused);
}


/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_InvitedCopyWith<CoreEvent_Invited> get copyWith => _$CoreEvent_InvitedCopyWithImpl<CoreEvent_Invited>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Invited&&(identical(other.sent, sent) || other.sent == sent)&&const DeepCollectionEquality().equals(other.refused, _refused));
}


@override
int get hashCode {
    return Object.hash(runtimeType,sent,const DeepCollectionEquality().hash(_refused));
}

@override
String toString() {
    return 'CoreEvent.invited(sent: $sent, refused: $refused)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_InvitedCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_InvitedCopyWith(CoreEvent_Invited value, $Res Function(CoreEvent_Invited) _then) = _$CoreEvent_InvitedCopyWithImpl;
@useResult
$Res call({
 int sent, List<String> refused
});




}
/// @nodoc
class _$CoreEvent_InvitedCopyWithImpl<$Res>
    implements $CoreEvent_InvitedCopyWith<$Res> {
  _$CoreEvent_InvitedCopyWithImpl(this._self, this._then);

  final CoreEvent_Invited _self;
  final $Res Function(CoreEvent_Invited) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? sent = null,Object? refused = null,}) {
  return _then(CoreEvent_Invited(
sent: null == sent ? _self.sent : sent // ignore: cast_nullable_to_non_nullable
as int,refused: null == refused ? _self._refused : refused // ignore: cast_nullable_to_non_nullable
as List<String>,
  ));
}


}

/// @nodoc


class CoreEvent_Opened extends CoreEvent {
  const CoreEvent_Opened({required this.channel, required  List<String> people}): _people = people,super._();
  

/// The conversation.
 final  ChannelRow channel;
/// The people it was asked for by, when it is not a channel.
 final  List<String> _people;
/// The people it was asked for by, when it is not a channel.
 List<String> get people {
  if (_people is EqualUnmodifiableListView) return _people;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_people);
}


/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_OpenedCopyWith<CoreEvent_Opened> get copyWith => _$CoreEvent_OpenedCopyWithImpl<CoreEvent_Opened>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Opened&&(identical(other.channel, channel) || other.channel == channel)&&const DeepCollectionEquality().equals(other.people, _people));
}


@override
int get hashCode {
    return Object.hash(runtimeType,channel,const DeepCollectionEquality().hash(_people));
}

@override
String toString() {
    return 'CoreEvent.opened(channel: $channel, people: $people)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_OpenedCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_OpenedCopyWith(CoreEvent_Opened value, $Res Function(CoreEvent_Opened) _then) = _$CoreEvent_OpenedCopyWithImpl;
@useResult
$Res call({
 ChannelRow channel, List<String> people
});




}
/// @nodoc
class _$CoreEvent_OpenedCopyWithImpl<$Res>
    implements $CoreEvent_OpenedCopyWith<$Res> {
  _$CoreEvent_OpenedCopyWithImpl(this._self, this._then);

  final CoreEvent_Opened _self;
  final $Res Function(CoreEvent_Opened) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? channel = null,Object? people = null,}) {
  return _then(CoreEvent_Opened(
channel: null == channel ? _self.channel : channel // ignore: cast_nullable_to_non_nullable
as ChannelRow,people: null == people ? _self._people : people // ignore: cast_nullable_to_non_nullable
as List<String>,
  ));
}


}

/// @nodoc


class CoreEvent_Typing extends CoreEvent {
  const CoreEvent_Typing({required this.channelId, required this.rootId, required this.userId, required this.name, required this.typing}): super._();
  

/// The channel they write in.
 final  String channelId;
/// The thread they reply in, or empty.
 final  String rootId;
/// Who it is.
 final  String userId;
/// Their name.
 final  String name;
/// False once what they wrote is there.
 final  bool typing;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_TypingCopyWith<CoreEvent_Typing> get copyWith => _$CoreEvent_TypingCopyWithImpl<CoreEvent_Typing>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Typing&&(identical(other.channelId, channelId) || other.channelId == channelId)&&(identical(other.rootId, rootId) || other.rootId == rootId)&&(identical(other.userId, userId) || other.userId == userId)&&(identical(other.name, name) || other.name == name)&&(identical(other.typing, typing) || other.typing == typing));
}


@override
int get hashCode {
    return Object.hash(runtimeType,channelId,rootId,userId,name,typing);
}

@override
String toString() {
    return 'CoreEvent.typing(channelId: $channelId, rootId: $rootId, userId: $userId, name: $name, typing: $typing)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_TypingCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_TypingCopyWith(CoreEvent_Typing value, $Res Function(CoreEvent_Typing) _then) = _$CoreEvent_TypingCopyWithImpl;
@useResult
$Res call({
 String channelId, String rootId, String userId, String name, bool typing
});




}
/// @nodoc
class _$CoreEvent_TypingCopyWithImpl<$Res>
    implements $CoreEvent_TypingCopyWith<$Res> {
  _$CoreEvent_TypingCopyWithImpl(this._self, this._then);

  final CoreEvent_Typing _self;
  final $Res Function(CoreEvent_Typing) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? channelId = null,Object? rootId = null,Object? userId = null,Object? name = null,Object? typing = null,}) {
  return _then(CoreEvent_Typing(
channelId: null == channelId ? _self.channelId : channelId // ignore: cast_nullable_to_non_nullable
as String,rootId: null == rootId ? _self.rootId : rootId // ignore: cast_nullable_to_non_nullable
as String,userId: null == userId ? _self.userId : userId // ignore: cast_nullable_to_non_nullable
as String,name: null == name ? _self.name : name // ignore: cast_nullable_to_non_nullable
as String,typing: null == typing ? _self.typing : typing // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class CoreEvent_Failed extends CoreEvent {
  const CoreEvent_Failed({required this.message}): super._();
  

/// Why, in a sentence.
 final  String message;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_FailedCopyWith<CoreEvent_Failed> get copyWith => _$CoreEvent_FailedCopyWithImpl<CoreEvent_Failed>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Failed&&(identical(other.message, message) || other.message == message));
}


@override
int get hashCode {
    return Object.hash(runtimeType,message);
}

@override
String toString() {
    return 'CoreEvent.failed(message: $message)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_FailedCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_FailedCopyWith(CoreEvent_Failed value, $Res Function(CoreEvent_Failed) _then) = _$CoreEvent_FailedCopyWithImpl;
@useResult
$Res call({
 String message
});




}
/// @nodoc
class _$CoreEvent_FailedCopyWithImpl<$Res>
    implements $CoreEvent_FailedCopyWith<$Res> {
  _$CoreEvent_FailedCopyWithImpl(this._self, this._then);

  final CoreEvent_Failed _self;
  final $Res Function(CoreEvent_Failed) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? message = null,}) {
  return _then(CoreEvent_Failed(
message: null == message ? _self.message : message // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class CoreEvent_Avatar extends CoreEvent {
  const CoreEvent_Avatar({required this.userId, required this.bytes}): super._();
  

/// Whose it is.
 final  String userId;
/// The image file. Empty when they have none anymore.
 final  Uint8List bytes;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_AvatarCopyWith<CoreEvent_Avatar> get copyWith => _$CoreEvent_AvatarCopyWithImpl<CoreEvent_Avatar>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Avatar&&(identical(other.userId, userId) || other.userId == userId)&&const DeepCollectionEquality().equals(other.bytes, bytes));
}


@override
int get hashCode {
    return Object.hash(runtimeType,userId,const DeepCollectionEquality().hash(bytes));
}

@override
String toString() {
    return 'CoreEvent.avatar(userId: $userId, bytes: $bytes)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_AvatarCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_AvatarCopyWith(CoreEvent_Avatar value, $Res Function(CoreEvent_Avatar) _then) = _$CoreEvent_AvatarCopyWithImpl;
@useResult
$Res call({
 String userId, Uint8List bytes
});




}
/// @nodoc
class _$CoreEvent_AvatarCopyWithImpl<$Res>
    implements $CoreEvent_AvatarCopyWith<$Res> {
  _$CoreEvent_AvatarCopyWithImpl(this._self, this._then);

  final CoreEvent_Avatar _self;
  final $Res Function(CoreEvent_Avatar) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? userId = null,Object? bytes = null,}) {
  return _then(CoreEvent_Avatar(
userId: null == userId ? _self.userId : userId // ignore: cast_nullable_to_non_nullable
as String,bytes: null == bytes ? _self.bytes : bytes // ignore: cast_nullable_to_non_nullable
as Uint8List,
  ));
}


}

/// @nodoc


class CoreEvent_TeamIcon extends CoreEvent {
  const CoreEvent_TeamIcon({required this.teamId, required this.bytes}): super._();
  

/// The team's id.
 final  String teamId;
/// The image file. Empty when it has none anymore.
 final  Uint8List bytes;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_TeamIconCopyWith<CoreEvent_TeamIcon> get copyWith => _$CoreEvent_TeamIconCopyWithImpl<CoreEvent_TeamIcon>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_TeamIcon&&(identical(other.teamId, teamId) || other.teamId == teamId)&&const DeepCollectionEquality().equals(other.bytes, bytes));
}


@override
int get hashCode {
    return Object.hash(runtimeType,teamId,const DeepCollectionEquality().hash(bytes));
}

@override
String toString() {
    return 'CoreEvent.teamIcon(teamId: $teamId, bytes: $bytes)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_TeamIconCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_TeamIconCopyWith(CoreEvent_TeamIcon value, $Res Function(CoreEvent_TeamIcon) _then) = _$CoreEvent_TeamIconCopyWithImpl;
@useResult
$Res call({
 String teamId, Uint8List bytes
});




}
/// @nodoc
class _$CoreEvent_TeamIconCopyWithImpl<$Res>
    implements $CoreEvent_TeamIconCopyWith<$Res> {
  _$CoreEvent_TeamIconCopyWithImpl(this._self, this._then);

  final CoreEvent_TeamIcon _self;
  final $Res Function(CoreEvent_TeamIcon) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? teamId = null,Object? bytes = null,}) {
  return _then(CoreEvent_TeamIcon(
teamId: null == teamId ? _self.teamId : teamId // ignore: cast_nullable_to_non_nullable
as String,bytes: null == bytes ? _self.bytes : bytes // ignore: cast_nullable_to_non_nullable
as Uint8List,
  ));
}


}

/// @nodoc


class CoreEvent_CustomEmoji extends CoreEvent {
  const CoreEvent_CustomEmoji({required this.name, required this.bytes}): super._();
  

/// Its name, without colons.
 final  String name;
/// The image file.
 final  Uint8List bytes;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_CustomEmojiCopyWith<CoreEvent_CustomEmoji> get copyWith => _$CoreEvent_CustomEmojiCopyWithImpl<CoreEvent_CustomEmoji>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_CustomEmoji&&(identical(other.name, name) || other.name == name)&&const DeepCollectionEquality().equals(other.bytes, bytes));
}


@override
int get hashCode {
    return Object.hash(runtimeType,name,const DeepCollectionEquality().hash(bytes));
}

@override
String toString() {
    return 'CoreEvent.customEmoji(name: $name, bytes: $bytes)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_CustomEmojiCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_CustomEmojiCopyWith(CoreEvent_CustomEmoji value, $Res Function(CoreEvent_CustomEmoji) _then) = _$CoreEvent_CustomEmojiCopyWithImpl;
@useResult
$Res call({
 String name, Uint8List bytes
});




}
/// @nodoc
class _$CoreEvent_CustomEmojiCopyWithImpl<$Res>
    implements $CoreEvent_CustomEmojiCopyWith<$Res> {
  _$CoreEvent_CustomEmojiCopyWithImpl(this._self, this._then);

  final CoreEvent_CustomEmoji _self;
  final $Res Function(CoreEvent_CustomEmoji) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? name = null,Object? bytes = null,}) {
  return _then(CoreEvent_CustomEmoji(
name: null == name ? _self.name : name // ignore: cast_nullable_to_non_nullable
as String,bytes: null == bytes ? _self.bytes : bytes // ignore: cast_nullable_to_non_nullable
as Uint8List,
  ));
}


}

/// @nodoc


class CoreEvent_DateFound extends CoreEvent {
  const CoreEvent_DateFound({required this.channelId, this.postId}): super._();
  

/// The channel's id.
 final  String channelId;
/// The message.
 final  String? postId;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_DateFoundCopyWith<CoreEvent_DateFound> get copyWith => _$CoreEvent_DateFoundCopyWithImpl<CoreEvent_DateFound>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_DateFound&&(identical(other.channelId, channelId) || other.channelId == channelId)&&(identical(other.postId, postId) || other.postId == postId));
}


@override
int get hashCode {
    return Object.hash(runtimeType,channelId,postId);
}

@override
String toString() {
    return 'CoreEvent.dateFound(channelId: $channelId, postId: $postId)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_DateFoundCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_DateFoundCopyWith(CoreEvent_DateFound value, $Res Function(CoreEvent_DateFound) _then) = _$CoreEvent_DateFoundCopyWithImpl;
@useResult
$Res call({
 String channelId, String? postId
});




}
/// @nodoc
class _$CoreEvent_DateFoundCopyWithImpl<$Res>
    implements $CoreEvent_DateFoundCopyWith<$Res> {
  _$CoreEvent_DateFoundCopyWithImpl(this._self, this._then);

  final CoreEvent_DateFound _self;
  final $Res Function(CoreEvent_DateFound) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? channelId = null,Object? postId = freezed,}) {
  return _then(CoreEvent_DateFound(
channelId: null == channelId ? _self.channelId : channelId // ignore: cast_nullable_to_non_nullable
as String,postId: freezed == postId ? _self.postId : postId // ignore: cast_nullable_to_non_nullable
as String?,
  ));
}


}

/// @nodoc


class CoreEvent_CommonTeams extends CoreEvent {
  const CoreEvent_CommonTeams({required this.channelId, required  List<(String, String,)> teams}): _teams = teams,super._();
  

/// The group message's id.
 final  String channelId;
/// Their ids and names.
 final  List<(String, String,)> _teams;
/// Their ids and names.
 List<(String, String,)> get teams {
  if (_teams is EqualUnmodifiableListView) return _teams;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_teams);
}


/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_CommonTeamsCopyWith<CoreEvent_CommonTeams> get copyWith => _$CoreEvent_CommonTeamsCopyWithImpl<CoreEvent_CommonTeams>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_CommonTeams&&(identical(other.channelId, channelId) || other.channelId == channelId)&&const DeepCollectionEquality().equals(other.teams, _teams));
}


@override
int get hashCode {
    return Object.hash(runtimeType,channelId,const DeepCollectionEquality().hash(_teams));
}

@override
String toString() {
    return 'CoreEvent.commonTeams(channelId: $channelId, teams: $teams)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_CommonTeamsCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_CommonTeamsCopyWith(CoreEvent_CommonTeams value, $Res Function(CoreEvent_CommonTeams) _then) = _$CoreEvent_CommonTeamsCopyWithImpl;
@useResult
$Res call({
 String channelId, List<(String, String,)> teams
});




}
/// @nodoc
class _$CoreEvent_CommonTeamsCopyWithImpl<$Res>
    implements $CoreEvent_CommonTeamsCopyWith<$Res> {
  _$CoreEvent_CommonTeamsCopyWithImpl(this._self, this._then);

  final CoreEvent_CommonTeams _self;
  final $Res Function(CoreEvent_CommonTeams) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? channelId = null,Object? teams = null,}) {
  return _then(CoreEvent_CommonTeams(
channelId: null == channelId ? _self.channelId : channelId // ignore: cast_nullable_to_non_nullable
as String,teams: null == teams ? _self._teams : teams // ignore: cast_nullable_to_non_nullable
as List<(String, String,)>,
  ));
}


}

/// @nodoc


class CoreEvent_Moved extends CoreEvent {
  const CoreEvent_Moved(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Moved);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'CoreEvent.moved()';
}


}




/// @nodoc


class CoreEvent_PublicLink extends CoreEvent {
  const CoreEvent_PublicLink({required this.fileId, required this.link}): super._();
  

/// The file's id.
 final  String fileId;
/// Its link, which works without signing in.
 final  String link;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_PublicLinkCopyWith<CoreEvent_PublicLink> get copyWith => _$CoreEvent_PublicLinkCopyWithImpl<CoreEvent_PublicLink>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_PublicLink&&(identical(other.fileId, fileId) || other.fileId == fileId)&&(identical(other.link, link) || other.link == link));
}


@override
int get hashCode {
    return Object.hash(runtimeType,fileId,link);
}

@override
String toString() {
    return 'CoreEvent.publicLink(fileId: $fileId, link: $link)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_PublicLinkCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_PublicLinkCopyWith(CoreEvent_PublicLink value, $Res Function(CoreEvent_PublicLink) _then) = _$CoreEvent_PublicLinkCopyWithImpl;
@useResult
$Res call({
 String fileId, String link
});




}
/// @nodoc
class _$CoreEvent_PublicLinkCopyWithImpl<$Res>
    implements $CoreEvent_PublicLinkCopyWith<$Res> {
  _$CoreEvent_PublicLinkCopyWithImpl(this._self, this._then);

  final CoreEvent_PublicLink _self;
  final $Res Function(CoreEvent_PublicLink) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? fileId = null,Object? link = null,}) {
  return _then(CoreEvent_PublicLink(
fileId: null == fileId ? _self.fileId : fileId // ignore: cast_nullable_to_non_nullable
as String,link: null == link ? _self.link : link // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class CoreEvent_Details extends CoreEvent {
  const CoreEvent_Details({required this.userId, required  List<Detail> rows}): _rows = rows,super._();
  

/// Whose it is.
 final  String userId;
/// What it says, in the admin's order.
 final  List<Detail> _rows;
/// What it says, in the admin's order.
 List<Detail> get rows {
  if (_rows is EqualUnmodifiableListView) return _rows;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_rows);
}


/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_DetailsCopyWith<CoreEvent_Details> get copyWith => _$CoreEvent_DetailsCopyWithImpl<CoreEvent_Details>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Details&&(identical(other.userId, userId) || other.userId == userId)&&const DeepCollectionEquality().equals(other.rows, _rows));
}


@override
int get hashCode {
    return Object.hash(runtimeType,userId,const DeepCollectionEquality().hash(_rows));
}

@override
String toString() {
    return 'CoreEvent.details(userId: $userId, rows: $rows)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_DetailsCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_DetailsCopyWith(CoreEvent_Details value, $Res Function(CoreEvent_Details) _then) = _$CoreEvent_DetailsCopyWithImpl;
@useResult
$Res call({
 String userId, List<Detail> rows
});




}
/// @nodoc
class _$CoreEvent_DetailsCopyWithImpl<$Res>
    implements $CoreEvent_DetailsCopyWith<$Res> {
  _$CoreEvent_DetailsCopyWithImpl(this._self, this._then);

  final CoreEvent_Details _self;
  final $Res Function(CoreEvent_Details) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? userId = null,Object? rows = null,}) {
  return _then(CoreEvent_Details(
userId: null == userId ? _self.userId : userId // ignore: cast_nullable_to_non_nullable
as String,rows: null == rows ? _self._rows : rows // ignore: cast_nullable_to_non_nullable
as List<Detail>,
  ));
}


}

/// @nodoc


class CoreEvent_OwnDetails extends CoreEvent {
  const CoreEvent_OwnDetails({required  List<OwnDetail> rows}): _rows = rows,super._();
  

/// All of it, in the admin's order.
 final  List<OwnDetail> _rows;
/// All of it, in the admin's order.
 List<OwnDetail> get rows {
  if (_rows is EqualUnmodifiableListView) return _rows;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_rows);
}


/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_OwnDetailsCopyWith<CoreEvent_OwnDetails> get copyWith => _$CoreEvent_OwnDetailsCopyWithImpl<CoreEvent_OwnDetails>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_OwnDetails&&const DeepCollectionEquality().equals(other.rows, _rows));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_rows));
}

@override
String toString() {
    return 'CoreEvent.ownDetails(rows: $rows)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_OwnDetailsCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_OwnDetailsCopyWith(CoreEvent_OwnDetails value, $Res Function(CoreEvent_OwnDetails) _then) = _$CoreEvent_OwnDetailsCopyWithImpl;
@useResult
$Res call({
 List<OwnDetail> rows
});




}
/// @nodoc
class _$CoreEvent_OwnDetailsCopyWithImpl<$Res>
    implements $CoreEvent_OwnDetailsCopyWith<$Res> {
  _$CoreEvent_OwnDetailsCopyWithImpl(this._self, this._then);

  final CoreEvent_OwnDetails _self;
  final $Res Function(CoreEvent_OwnDetails) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? rows = null,}) {
  return _then(CoreEvent_OwnDetails(
rows: null == rows ? _self._rows : rows // ignore: cast_nullable_to_non_nullable
as List<OwnDetail>,
  ));
}


}

/// @nodoc


class CoreEvent_Terms extends CoreEvent {
  const CoreEvent_Terms({required this.id, required  List<RichBlock> blocks, required this.site}): _blocks = blocks,super._();
  

/// The terms' id, or empty.
 final  String id;
/// What they say.
 final  List<RichBlock> _blocks;
/// What they say.
 List<RichBlock> get blocks {
  if (_blocks is EqualUnmodifiableListView) return _blocks;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_blocks);
}

/// The server's name.
 final  String site;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_TermsCopyWith<CoreEvent_Terms> get copyWith => _$CoreEvent_TermsCopyWithImpl<CoreEvent_Terms>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Terms&&(identical(other.id, id) || other.id == id)&&const DeepCollectionEquality().equals(other.blocks, _blocks)&&(identical(other.site, site) || other.site == site));
}


@override
int get hashCode {
    return Object.hash(runtimeType,id,const DeepCollectionEquality().hash(_blocks),site);
}

@override
String toString() {
    return 'CoreEvent.terms(id: $id, blocks: $blocks, site: $site)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_TermsCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_TermsCopyWith(CoreEvent_Terms value, $Res Function(CoreEvent_Terms) _then) = _$CoreEvent_TermsCopyWithImpl;
@useResult
$Res call({
 String id, List<RichBlock> blocks, String site
});




}
/// @nodoc
class _$CoreEvent_TermsCopyWithImpl<$Res>
    implements $CoreEvent_TermsCopyWith<$Res> {
  _$CoreEvent_TermsCopyWithImpl(this._self, this._then);

  final CoreEvent_Terms _self;
  final $Res Function(CoreEvent_Terms) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? id = null,Object? blocks = null,Object? site = null,}) {
  return _then(CoreEvent_Terms(
id: null == id ? _self.id : id // ignore: cast_nullable_to_non_nullable
as String,blocks: null == blocks ? _self._blocks : blocks // ignore: cast_nullable_to_non_nullable
as List<RichBlock>,site: null == site ? _self.site : site // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class CoreEvent_Chosen extends CoreEvent {
  const CoreEvent_Chosen(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Chosen);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'CoreEvent.chosen()';
}


}




/// @nodoc


class CoreEvent_OwnEmoji extends CoreEvent {
  const CoreEvent_OwnEmoji({required  List<String> names}): _names = names,super._();
  

/// The names of all of them.
 final  List<String> _names;
/// The names of all of them.
 List<String> get names {
  if (_names is EqualUnmodifiableListView) return _names;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_names);
}


/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_OwnEmojiCopyWith<CoreEvent_OwnEmoji> get copyWith => _$CoreEvent_OwnEmojiCopyWithImpl<CoreEvent_OwnEmoji>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_OwnEmoji&&const DeepCollectionEquality().equals(other.names, _names));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_names));
}

@override
String toString() {
    return 'CoreEvent.ownEmoji(names: $names)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_OwnEmojiCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_OwnEmojiCopyWith(CoreEvent_OwnEmoji value, $Res Function(CoreEvent_OwnEmoji) _then) = _$CoreEvent_OwnEmojiCopyWithImpl;
@useResult
$Res call({
 List<String> names
});




}
/// @nodoc
class _$CoreEvent_OwnEmojiCopyWithImpl<$Res>
    implements $CoreEvent_OwnEmojiCopyWith<$Res> {
  _$CoreEvent_OwnEmojiCopyWithImpl(this._self, this._then);

  final CoreEvent_OwnEmoji _self;
  final $Res Function(CoreEvent_OwnEmoji) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? names = null,}) {
  return _then(CoreEvent_OwnEmoji(
names: null == names ? _self._names : names // ignore: cast_nullable_to_non_nullable
as List<String>,
  ));
}


}

/// @nodoc


class CoreEvent_Image extends CoreEvent {
  const CoreEvent_Image({required this.fileId, this.bytes}): super._();
  

/// The file's id.
 final  String fileId;
/// The image file. Null when it could not be loaded.
 final  Uint8List? bytes;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_ImageCopyWith<CoreEvent_Image> get copyWith => _$CoreEvent_ImageCopyWithImpl<CoreEvent_Image>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Image&&(identical(other.fileId, fileId) || other.fileId == fileId)&&const DeepCollectionEquality().equals(other.bytes, bytes));
}


@override
int get hashCode {
    return Object.hash(runtimeType,fileId,const DeepCollectionEquality().hash(bytes));
}

@override
String toString() {
    return 'CoreEvent.image(fileId: $fileId, bytes: $bytes)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_ImageCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_ImageCopyWith(CoreEvent_Image value, $Res Function(CoreEvent_Image) _then) = _$CoreEvent_ImageCopyWithImpl;
@useResult
$Res call({
 String fileId, Uint8List? bytes
});




}
/// @nodoc
class _$CoreEvent_ImageCopyWithImpl<$Res>
    implements $CoreEvent_ImageCopyWith<$Res> {
  _$CoreEvent_ImageCopyWithImpl(this._self, this._then);

  final CoreEvent_Image _self;
  final $Res Function(CoreEvent_Image) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? fileId = null,Object? bytes = freezed,}) {
  return _then(CoreEvent_Image(
fileId: null == fileId ? _self.fileId : fileId // ignore: cast_nullable_to_non_nullable
as String,bytes: freezed == bytes ? _self.bytes : bytes // ignore: cast_nullable_to_non_nullable
as Uint8List?,
  ));
}


}

/// @nodoc


class CoreEvent_Upload extends CoreEvent {
  const CoreEvent_Upload({required this.id, required this.state}): super._();
  

/// The id it was given.
 final  String id;
/// How far it is.
 final  Transfer state;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_UploadCopyWith<CoreEvent_Upload> get copyWith => _$CoreEvent_UploadCopyWithImpl<CoreEvent_Upload>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Upload&&(identical(other.id, id) || other.id == id)&&(identical(other.state, state) || other.state == state));
}


@override
int get hashCode {
    return Object.hash(runtimeType,id,state);
}

@override
String toString() {
    return 'CoreEvent.upload(id: $id, state: $state)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_UploadCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_UploadCopyWith(CoreEvent_Upload value, $Res Function(CoreEvent_Upload) _then) = _$CoreEvent_UploadCopyWithImpl;
@useResult
$Res call({
 String id, Transfer state
});


$TransferCopyWith<$Res> get state;

}
/// @nodoc
class _$CoreEvent_UploadCopyWithImpl<$Res>
    implements $CoreEvent_UploadCopyWith<$Res> {
  _$CoreEvent_UploadCopyWithImpl(this._self, this._then);

  final CoreEvent_Upload _self;
  final $Res Function(CoreEvent_Upload) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? id = null,Object? state = null,}) {
  return _then(CoreEvent_Upload(
id: null == id ? _self.id : id // ignore: cast_nullable_to_non_nullable
as String,state: null == state ? _self.state : state // ignore: cast_nullable_to_non_nullable
as Transfer,
  ));
}

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@override
@pragma('vm:prefer-inline')
$TransferCopyWith<$Res> get state {
  
  return $TransferCopyWith<$Res>(_self.state, (value) {
    return _then(_self.copyWith(state: value));
  });
}
}

/// @nodoc


class CoreEvent_Download extends CoreEvent {
  const CoreEvent_Download({required this.fileId, required this.state}): super._();
  

/// The file's id.
 final  String fileId;
/// How far it is.
 final  Transfer state;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CoreEvent_DownloadCopyWith<CoreEvent_Download> get copyWith => _$CoreEvent_DownloadCopyWithImpl<CoreEvent_Download>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CoreEvent_Download&&(identical(other.fileId, fileId) || other.fileId == fileId)&&(identical(other.state, state) || other.state == state));
}


@override
int get hashCode {
    return Object.hash(runtimeType,fileId,state);
}

@override
String toString() {
    return 'CoreEvent.download(fileId: $fileId, state: $state)';
}


}

/// @nodoc
abstract mixin class $CoreEvent_DownloadCopyWith<$Res> implements $CoreEventCopyWith<$Res> {
  factory $CoreEvent_DownloadCopyWith(CoreEvent_Download value, $Res Function(CoreEvent_Download) _then) = _$CoreEvent_DownloadCopyWithImpl;
@useResult
$Res call({
 String fileId, Transfer state
});


$TransferCopyWith<$Res> get state;

}
/// @nodoc
class _$CoreEvent_DownloadCopyWithImpl<$Res>
    implements $CoreEvent_DownloadCopyWith<$Res> {
  _$CoreEvent_DownloadCopyWithImpl(this._self, this._then);

  final CoreEvent_Download _self;
  final $Res Function(CoreEvent_Download) _then;

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? fileId = null,Object? state = null,}) {
  return _then(CoreEvent_Download(
fileId: null == fileId ? _self.fileId : fileId // ignore: cast_nullable_to_non_nullable
as String,state: null == state ? _self.state : state // ignore: cast_nullable_to_non_nullable
as Transfer,
  ));
}

/// Create a copy of CoreEvent
/// with the given fields replaced by the non-null parameter values.
@override
@pragma('vm:prefer-inline')
$TransferCopyWith<$Res> get state {
  
  return $TransferCopyWith<$Res>(_self.state, (value) {
    return _then(_self.copyWith(state: value));
  });
}
}

/// @nodoc
mixin _$DisplayChange {

 Object get field0;



@override
bool operator ==(Object other) {
  final _this = this as DisplayChange;
  return identical(this, other) || (other.runtimeType == runtimeType&&other is DisplayChange&&const DeepCollectionEquality().equals(other.field0, _this.field0));
}


@override
int get hashCode {
  final _this = this as DisplayChange;
  return Object.hash(runtimeType,const DeepCollectionEquality().hash(_this.field0));
}

@override
String toString() {
  final _this = this as DisplayChange;
  return 'DisplayChange(field0: ${_this.field0})';
}


}

/// @nodoc
class $DisplayChangeCopyWith<$Res>  {
$DisplayChangeCopyWith(DisplayChange _, $Res Function(DisplayChange) __);
}


/// Adds pattern-matching-related methods to [DisplayChange].
extension DisplayChangePatterns on DisplayChange {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( DisplayChange_Names value)?  names,TResult Function( DisplayChange_Clock value)?  clock,TResult Function( DisplayChange_Emoticons value)?  emoticons,TResult Function( DisplayChange_LinkPreviews value)?  linkPreviews,TResult Function( DisplayChange_CollapsePreviews value)?  collapsePreviews,TResult Function( DisplayChange_Joins value)?  joins,TResult Function( DisplayChange_Threads value)?  threads,TResult Function( DisplayChange_GroupUnreads value)?  groupUnreads,required TResult orElse(),}){
final _that = this;
switch (_that) {
case DisplayChange_Names() when names != null:
return names(_that);case DisplayChange_Clock() when clock != null:
return clock(_that);case DisplayChange_Emoticons() when emoticons != null:
return emoticons(_that);case DisplayChange_LinkPreviews() when linkPreviews != null:
return linkPreviews(_that);case DisplayChange_CollapsePreviews() when collapsePreviews != null:
return collapsePreviews(_that);case DisplayChange_Joins() when joins != null:
return joins(_that);case DisplayChange_Threads() when threads != null:
return threads(_that);case DisplayChange_GroupUnreads() when groupUnreads != null:
return groupUnreads(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( DisplayChange_Names value)  names,required TResult Function( DisplayChange_Clock value)  clock,required TResult Function( DisplayChange_Emoticons value)  emoticons,required TResult Function( DisplayChange_LinkPreviews value)  linkPreviews,required TResult Function( DisplayChange_CollapsePreviews value)  collapsePreviews,required TResult Function( DisplayChange_Joins value)  joins,required TResult Function( DisplayChange_Threads value)  threads,required TResult Function( DisplayChange_GroupUnreads value)  groupUnreads,}){
final _that = this;
switch (_that) {
case DisplayChange_Names():
return names(_that);case DisplayChange_Clock():
return clock(_that);case DisplayChange_Emoticons():
return emoticons(_that);case DisplayChange_LinkPreviews():
return linkPreviews(_that);case DisplayChange_CollapsePreviews():
return collapsePreviews(_that);case DisplayChange_Joins():
return joins(_that);case DisplayChange_Threads():
return threads(_that);case DisplayChange_GroupUnreads():
return groupUnreads(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( DisplayChange_Names value)?  names,TResult? Function( DisplayChange_Clock value)?  clock,TResult? Function( DisplayChange_Emoticons value)?  emoticons,TResult? Function( DisplayChange_LinkPreviews value)?  linkPreviews,TResult? Function( DisplayChange_CollapsePreviews value)?  collapsePreviews,TResult? Function( DisplayChange_Joins value)?  joins,TResult? Function( DisplayChange_Threads value)?  threads,TResult? Function( DisplayChange_GroupUnreads value)?  groupUnreads,}){
final _that = this;
switch (_that) {
case DisplayChange_Names() when names != null:
return names(_that);case DisplayChange_Clock() when clock != null:
return clock(_that);case DisplayChange_Emoticons() when emoticons != null:
return emoticons(_that);case DisplayChange_LinkPreviews() when linkPreviews != null:
return linkPreviews(_that);case DisplayChange_CollapsePreviews() when collapsePreviews != null:
return collapsePreviews(_that);case DisplayChange_Joins() when joins != null:
return joins(_that);case DisplayChange_Threads() when threads != null:
return threads(_that);case DisplayChange_GroupUnreads() when groupUnreads != null:
return groupUnreads(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( NameStyle field0)?  names,TResult Function( Clock field0)?  clock,TResult Function( bool field0)?  emoticons,TResult Function( bool field0)?  linkPreviews,TResult Function( bool field0)?  collapsePreviews,TResult Function( bool field0)?  joins,TResult Function( bool field0)?  threads,TResult Function( bool field0)?  groupUnreads,required TResult orElse(),}) {final _that = this;
switch (_that) {
case DisplayChange_Names() when names != null:
return names(_that.field0);case DisplayChange_Clock() when clock != null:
return clock(_that.field0);case DisplayChange_Emoticons() when emoticons != null:
return emoticons(_that.field0);case DisplayChange_LinkPreviews() when linkPreviews != null:
return linkPreviews(_that.field0);case DisplayChange_CollapsePreviews() when collapsePreviews != null:
return collapsePreviews(_that.field0);case DisplayChange_Joins() when joins != null:
return joins(_that.field0);case DisplayChange_Threads() when threads != null:
return threads(_that.field0);case DisplayChange_GroupUnreads() when groupUnreads != null:
return groupUnreads(_that.field0);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( NameStyle field0)  names,required TResult Function( Clock field0)  clock,required TResult Function( bool field0)  emoticons,required TResult Function( bool field0)  linkPreviews,required TResult Function( bool field0)  collapsePreviews,required TResult Function( bool field0)  joins,required TResult Function( bool field0)  threads,required TResult Function( bool field0)  groupUnreads,}) {final _that = this;
switch (_that) {
case DisplayChange_Names():
return names(_that.field0);case DisplayChange_Clock():
return clock(_that.field0);case DisplayChange_Emoticons():
return emoticons(_that.field0);case DisplayChange_LinkPreviews():
return linkPreviews(_that.field0);case DisplayChange_CollapsePreviews():
return collapsePreviews(_that.field0);case DisplayChange_Joins():
return joins(_that.field0);case DisplayChange_Threads():
return threads(_that.field0);case DisplayChange_GroupUnreads():
return groupUnreads(_that.field0);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( NameStyle field0)?  names,TResult? Function( Clock field0)?  clock,TResult? Function( bool field0)?  emoticons,TResult? Function( bool field0)?  linkPreviews,TResult? Function( bool field0)?  collapsePreviews,TResult? Function( bool field0)?  joins,TResult? Function( bool field0)?  threads,TResult? Function( bool field0)?  groupUnreads,}) {final _that = this;
switch (_that) {
case DisplayChange_Names() when names != null:
return names(_that.field0);case DisplayChange_Clock() when clock != null:
return clock(_that.field0);case DisplayChange_Emoticons() when emoticons != null:
return emoticons(_that.field0);case DisplayChange_LinkPreviews() when linkPreviews != null:
return linkPreviews(_that.field0);case DisplayChange_CollapsePreviews() when collapsePreviews != null:
return collapsePreviews(_that.field0);case DisplayChange_Joins() when joins != null:
return joins(_that.field0);case DisplayChange_Threads() when threads != null:
return threads(_that.field0);case DisplayChange_GroupUnreads() when groupUnreads != null:
return groupUnreads(_that.field0);case _:
  return null;

}
}

}

/// @nodoc


class DisplayChange_Names extends DisplayChange {
  const DisplayChange_Names(this.field0): super._();
  

@override final  NameStyle field0;

/// Create a copy of DisplayChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$DisplayChange_NamesCopyWith<DisplayChange_Names> get copyWith => _$DisplayChange_NamesCopyWithImpl<DisplayChange_Names>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is DisplayChange_Names&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode {
    return Object.hash(runtimeType,field0);
}

@override
String toString() {
    return 'DisplayChange.names(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $DisplayChange_NamesCopyWith<$Res> implements $DisplayChangeCopyWith<$Res> {
  factory $DisplayChange_NamesCopyWith(DisplayChange_Names value, $Res Function(DisplayChange_Names) _then) = _$DisplayChange_NamesCopyWithImpl;
@useResult
$Res call({
 NameStyle field0
});




}
/// @nodoc
class _$DisplayChange_NamesCopyWithImpl<$Res>
    implements $DisplayChange_NamesCopyWith<$Res> {
  _$DisplayChange_NamesCopyWithImpl(this._self, this._then);

  final DisplayChange_Names _self;
  final $Res Function(DisplayChange_Names) _then;

/// Create a copy of DisplayChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(DisplayChange_Names(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as NameStyle,
  ));
}


}

/// @nodoc


class DisplayChange_Clock extends DisplayChange {
  const DisplayChange_Clock(this.field0): super._();
  

@override final  Clock field0;

/// Create a copy of DisplayChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$DisplayChange_ClockCopyWith<DisplayChange_Clock> get copyWith => _$DisplayChange_ClockCopyWithImpl<DisplayChange_Clock>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is DisplayChange_Clock&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode {
    return Object.hash(runtimeType,field0);
}

@override
String toString() {
    return 'DisplayChange.clock(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $DisplayChange_ClockCopyWith<$Res> implements $DisplayChangeCopyWith<$Res> {
  factory $DisplayChange_ClockCopyWith(DisplayChange_Clock value, $Res Function(DisplayChange_Clock) _then) = _$DisplayChange_ClockCopyWithImpl;
@useResult
$Res call({
 Clock field0
});




}
/// @nodoc
class _$DisplayChange_ClockCopyWithImpl<$Res>
    implements $DisplayChange_ClockCopyWith<$Res> {
  _$DisplayChange_ClockCopyWithImpl(this._self, this._then);

  final DisplayChange_Clock _self;
  final $Res Function(DisplayChange_Clock) _then;

/// Create a copy of DisplayChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(DisplayChange_Clock(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as Clock,
  ));
}


}

/// @nodoc


class DisplayChange_Emoticons extends DisplayChange {
  const DisplayChange_Emoticons(this.field0): super._();
  

@override final  bool field0;

/// Create a copy of DisplayChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$DisplayChange_EmoticonsCopyWith<DisplayChange_Emoticons> get copyWith => _$DisplayChange_EmoticonsCopyWithImpl<DisplayChange_Emoticons>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is DisplayChange_Emoticons&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode {
    return Object.hash(runtimeType,field0);
}

@override
String toString() {
    return 'DisplayChange.emoticons(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $DisplayChange_EmoticonsCopyWith<$Res> implements $DisplayChangeCopyWith<$Res> {
  factory $DisplayChange_EmoticonsCopyWith(DisplayChange_Emoticons value, $Res Function(DisplayChange_Emoticons) _then) = _$DisplayChange_EmoticonsCopyWithImpl;
@useResult
$Res call({
 bool field0
});




}
/// @nodoc
class _$DisplayChange_EmoticonsCopyWithImpl<$Res>
    implements $DisplayChange_EmoticonsCopyWith<$Res> {
  _$DisplayChange_EmoticonsCopyWithImpl(this._self, this._then);

  final DisplayChange_Emoticons _self;
  final $Res Function(DisplayChange_Emoticons) _then;

/// Create a copy of DisplayChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(DisplayChange_Emoticons(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class DisplayChange_LinkPreviews extends DisplayChange {
  const DisplayChange_LinkPreviews(this.field0): super._();
  

@override final  bool field0;

/// Create a copy of DisplayChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$DisplayChange_LinkPreviewsCopyWith<DisplayChange_LinkPreviews> get copyWith => _$DisplayChange_LinkPreviewsCopyWithImpl<DisplayChange_LinkPreviews>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is DisplayChange_LinkPreviews&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode {
    return Object.hash(runtimeType,field0);
}

@override
String toString() {
    return 'DisplayChange.linkPreviews(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $DisplayChange_LinkPreviewsCopyWith<$Res> implements $DisplayChangeCopyWith<$Res> {
  factory $DisplayChange_LinkPreviewsCopyWith(DisplayChange_LinkPreviews value, $Res Function(DisplayChange_LinkPreviews) _then) = _$DisplayChange_LinkPreviewsCopyWithImpl;
@useResult
$Res call({
 bool field0
});




}
/// @nodoc
class _$DisplayChange_LinkPreviewsCopyWithImpl<$Res>
    implements $DisplayChange_LinkPreviewsCopyWith<$Res> {
  _$DisplayChange_LinkPreviewsCopyWithImpl(this._self, this._then);

  final DisplayChange_LinkPreviews _self;
  final $Res Function(DisplayChange_LinkPreviews) _then;

/// Create a copy of DisplayChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(DisplayChange_LinkPreviews(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class DisplayChange_CollapsePreviews extends DisplayChange {
  const DisplayChange_CollapsePreviews(this.field0): super._();
  

@override final  bool field0;

/// Create a copy of DisplayChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$DisplayChange_CollapsePreviewsCopyWith<DisplayChange_CollapsePreviews> get copyWith => _$DisplayChange_CollapsePreviewsCopyWithImpl<DisplayChange_CollapsePreviews>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is DisplayChange_CollapsePreviews&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode {
    return Object.hash(runtimeType,field0);
}

@override
String toString() {
    return 'DisplayChange.collapsePreviews(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $DisplayChange_CollapsePreviewsCopyWith<$Res> implements $DisplayChangeCopyWith<$Res> {
  factory $DisplayChange_CollapsePreviewsCopyWith(DisplayChange_CollapsePreviews value, $Res Function(DisplayChange_CollapsePreviews) _then) = _$DisplayChange_CollapsePreviewsCopyWithImpl;
@useResult
$Res call({
 bool field0
});




}
/// @nodoc
class _$DisplayChange_CollapsePreviewsCopyWithImpl<$Res>
    implements $DisplayChange_CollapsePreviewsCopyWith<$Res> {
  _$DisplayChange_CollapsePreviewsCopyWithImpl(this._self, this._then);

  final DisplayChange_CollapsePreviews _self;
  final $Res Function(DisplayChange_CollapsePreviews) _then;

/// Create a copy of DisplayChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(DisplayChange_CollapsePreviews(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class DisplayChange_Joins extends DisplayChange {
  const DisplayChange_Joins(this.field0): super._();
  

@override final  bool field0;

/// Create a copy of DisplayChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$DisplayChange_JoinsCopyWith<DisplayChange_Joins> get copyWith => _$DisplayChange_JoinsCopyWithImpl<DisplayChange_Joins>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is DisplayChange_Joins&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode {
    return Object.hash(runtimeType,field0);
}

@override
String toString() {
    return 'DisplayChange.joins(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $DisplayChange_JoinsCopyWith<$Res> implements $DisplayChangeCopyWith<$Res> {
  factory $DisplayChange_JoinsCopyWith(DisplayChange_Joins value, $Res Function(DisplayChange_Joins) _then) = _$DisplayChange_JoinsCopyWithImpl;
@useResult
$Res call({
 bool field0
});




}
/// @nodoc
class _$DisplayChange_JoinsCopyWithImpl<$Res>
    implements $DisplayChange_JoinsCopyWith<$Res> {
  _$DisplayChange_JoinsCopyWithImpl(this._self, this._then);

  final DisplayChange_Joins _self;
  final $Res Function(DisplayChange_Joins) _then;

/// Create a copy of DisplayChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(DisplayChange_Joins(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class DisplayChange_Threads extends DisplayChange {
  const DisplayChange_Threads(this.field0): super._();
  

@override final  bool field0;

/// Create a copy of DisplayChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$DisplayChange_ThreadsCopyWith<DisplayChange_Threads> get copyWith => _$DisplayChange_ThreadsCopyWithImpl<DisplayChange_Threads>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is DisplayChange_Threads&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode {
    return Object.hash(runtimeType,field0);
}

@override
String toString() {
    return 'DisplayChange.threads(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $DisplayChange_ThreadsCopyWith<$Res> implements $DisplayChangeCopyWith<$Res> {
  factory $DisplayChange_ThreadsCopyWith(DisplayChange_Threads value, $Res Function(DisplayChange_Threads) _then) = _$DisplayChange_ThreadsCopyWithImpl;
@useResult
$Res call({
 bool field0
});




}
/// @nodoc
class _$DisplayChange_ThreadsCopyWithImpl<$Res>
    implements $DisplayChange_ThreadsCopyWith<$Res> {
  _$DisplayChange_ThreadsCopyWithImpl(this._self, this._then);

  final DisplayChange_Threads _self;
  final $Res Function(DisplayChange_Threads) _then;

/// Create a copy of DisplayChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(DisplayChange_Threads(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class DisplayChange_GroupUnreads extends DisplayChange {
  const DisplayChange_GroupUnreads(this.field0): super._();
  

@override final  bool field0;

/// Create a copy of DisplayChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$DisplayChange_GroupUnreadsCopyWith<DisplayChange_GroupUnreads> get copyWith => _$DisplayChange_GroupUnreadsCopyWithImpl<DisplayChange_GroupUnreads>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is DisplayChange_GroupUnreads&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode {
    return Object.hash(runtimeType,field0);
}

@override
String toString() {
    return 'DisplayChange.groupUnreads(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $DisplayChange_GroupUnreadsCopyWith<$Res> implements $DisplayChangeCopyWith<$Res> {
  factory $DisplayChange_GroupUnreadsCopyWith(DisplayChange_GroupUnreads value, $Res Function(DisplayChange_GroupUnreads) _then) = _$DisplayChange_GroupUnreadsCopyWithImpl;
@useResult
$Res call({
 bool field0
});




}
/// @nodoc
class _$DisplayChange_GroupUnreadsCopyWithImpl<$Res>
    implements $DisplayChange_GroupUnreadsCopyWith<$Res> {
  _$DisplayChange_GroupUnreadsCopyWithImpl(this._self, this._then);

  final DisplayChange_GroupUnreads _self;
  final $Res Function(DisplayChange_GroupUnreads) _then;

/// Create a copy of DisplayChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(DisplayChange_GroupUnreads(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc
mixin _$ForwardPlace {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ForwardPlace);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ForwardPlace()';
}


}

/// @nodoc
class $ForwardPlaceCopyWith<$Res>  {
$ForwardPlaceCopyWith(ForwardPlace _, $Res Function(ForwardPlace) __);
}


/// Adds pattern-matching-related methods to [ForwardPlace].
extension ForwardPlacePatterns on ForwardPlace {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( ForwardPlace_Anywhere value)?  anywhere,TResult Function( ForwardPlace_Home value)?  home,TResult Function( ForwardPlace_Unknown value)?  unknown,required TResult orElse(),}){
final _that = this;
switch (_that) {
case ForwardPlace_Anywhere() when anywhere != null:
return anywhere(_that);case ForwardPlace_Home() when home != null:
return home(_that);case ForwardPlace_Unknown() when unknown != null:
return unknown(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( ForwardPlace_Anywhere value)  anywhere,required TResult Function( ForwardPlace_Home value)  home,required TResult Function( ForwardPlace_Unknown value)  unknown,}){
final _that = this;
switch (_that) {
case ForwardPlace_Anywhere():
return anywhere(_that);case ForwardPlace_Home():
return home(_that);case ForwardPlace_Unknown():
return unknown(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( ForwardPlace_Anywhere value)?  anywhere,TResult? Function( ForwardPlace_Home value)?  home,TResult? Function( ForwardPlace_Unknown value)?  unknown,}){
final _that = this;
switch (_that) {
case ForwardPlace_Anywhere() when anywhere != null:
return anywhere(_that);case ForwardPlace_Home() when home != null:
return home(_that);case ForwardPlace_Unknown() when unknown != null:
return unknown(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  anywhere,TResult Function( ForwardHome field0)?  home,TResult Function()?  unknown,required TResult orElse(),}) {final _that = this;
switch (_that) {
case ForwardPlace_Anywhere() when anywhere != null:
return anywhere();case ForwardPlace_Home() when home != null:
return home(_that.field0);case ForwardPlace_Unknown() when unknown != null:
return unknown();case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  anywhere,required TResult Function( ForwardHome field0)  home,required TResult Function()  unknown,}) {final _that = this;
switch (_that) {
case ForwardPlace_Anywhere():
return anywhere();case ForwardPlace_Home():
return home(_that.field0);case ForwardPlace_Unknown():
return unknown();}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  anywhere,TResult? Function( ForwardHome field0)?  home,TResult? Function()?  unknown,}) {final _that = this;
switch (_that) {
case ForwardPlace_Anywhere() when anywhere != null:
return anywhere();case ForwardPlace_Home() when home != null:
return home(_that.field0);case ForwardPlace_Unknown() when unknown != null:
return unknown();case _:
  return null;

}
}

}

/// @nodoc


class ForwardPlace_Anywhere extends ForwardPlace {
  const ForwardPlace_Anywhere(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ForwardPlace_Anywhere);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ForwardPlace.anywhere()';
}


}




/// @nodoc


class ForwardPlace_Home extends ForwardPlace {
  const ForwardPlace_Home(this.field0): super._();
  

 final  ForwardHome field0;

/// Create a copy of ForwardPlace
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ForwardPlace_HomeCopyWith<ForwardPlace_Home> get copyWith => _$ForwardPlace_HomeCopyWithImpl<ForwardPlace_Home>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ForwardPlace_Home&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode {
    return Object.hash(runtimeType,field0);
}

@override
String toString() {
    return 'ForwardPlace.home(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $ForwardPlace_HomeCopyWith<$Res> implements $ForwardPlaceCopyWith<$Res> {
  factory $ForwardPlace_HomeCopyWith(ForwardPlace_Home value, $Res Function(ForwardPlace_Home) _then) = _$ForwardPlace_HomeCopyWithImpl;
@useResult
$Res call({
 ForwardHome field0
});




}
/// @nodoc
class _$ForwardPlace_HomeCopyWithImpl<$Res>
    implements $ForwardPlace_HomeCopyWith<$Res> {
  _$ForwardPlace_HomeCopyWithImpl(this._self, this._then);

  final ForwardPlace_Home _self;
  final $Res Function(ForwardPlace_Home) _then;

/// Create a copy of ForwardPlace
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(ForwardPlace_Home(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as ForwardHome,
  ));
}


}

/// @nodoc


class ForwardPlace_Unknown extends ForwardPlace {
  const ForwardPlace_Unknown(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ForwardPlace_Unknown);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ForwardPlace.unknown()';
}


}




/// @nodoc
mixin _$LinkPlace {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is LinkPlace);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'LinkPlace()';
}


}

/// @nodoc
class $LinkPlaceCopyWith<$Res>  {
$LinkPlaceCopyWith(LinkPlace _, $Res Function(LinkPlace) __);
}


/// Adds pattern-matching-related methods to [LinkPlace].
extension LinkPlacePatterns on LinkPlace {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( LinkPlace_Channel value)?  channel,TResult Function( LinkPlace_Join value)?  join,TResult Function( LinkPlace_Person value)?  person,TResult Function( LinkPlace_Nowhere value)?  nowhere,required TResult orElse(),}){
final _that = this;
switch (_that) {
case LinkPlace_Channel() when channel != null:
return channel(_that);case LinkPlace_Join() when join != null:
return join(_that);case LinkPlace_Person() when person != null:
return person(_that);case LinkPlace_Nowhere() when nowhere != null:
return nowhere(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( LinkPlace_Channel value)  channel,required TResult Function( LinkPlace_Join value)  join,required TResult Function( LinkPlace_Person value)  person,required TResult Function( LinkPlace_Nowhere value)  nowhere,}){
final _that = this;
switch (_that) {
case LinkPlace_Channel():
return channel(_that);case LinkPlace_Join():
return join(_that);case LinkPlace_Person():
return person(_that);case LinkPlace_Nowhere():
return nowhere(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( LinkPlace_Channel value)?  channel,TResult? Function( LinkPlace_Join value)?  join,TResult? Function( LinkPlace_Person value)?  person,TResult? Function( LinkPlace_Nowhere value)?  nowhere,}){
final _that = this;
switch (_that) {
case LinkPlace_Channel() when channel != null:
return channel(_that);case LinkPlace_Join() when join != null:
return join(_that);case LinkPlace_Person() when person != null:
return person(_that);case LinkPlace_Nowhere() when nowhere != null:
return nowhere(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( ChannelRow channel,  String postId)?  channel,TResult Function( ChannelRow channel,  String postId)?  join,TResult Function( PersonRow person)?  person,TResult Function( String reason)?  nowhere,required TResult orElse(),}) {final _that = this;
switch (_that) {
case LinkPlace_Channel() when channel != null:
return channel(_that.channel,_that.postId);case LinkPlace_Join() when join != null:
return join(_that.channel,_that.postId);case LinkPlace_Person() when person != null:
return person(_that.person);case LinkPlace_Nowhere() when nowhere != null:
return nowhere(_that.reason);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( ChannelRow channel,  String postId)  channel,required TResult Function( ChannelRow channel,  String postId)  join,required TResult Function( PersonRow person)  person,required TResult Function( String reason)  nowhere,}) {final _that = this;
switch (_that) {
case LinkPlace_Channel():
return channel(_that.channel,_that.postId);case LinkPlace_Join():
return join(_that.channel,_that.postId);case LinkPlace_Person():
return person(_that.person);case LinkPlace_Nowhere():
return nowhere(_that.reason);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( ChannelRow channel,  String postId)?  channel,TResult? Function( ChannelRow channel,  String postId)?  join,TResult? Function( PersonRow person)?  person,TResult? Function( String reason)?  nowhere,}) {final _that = this;
switch (_that) {
case LinkPlace_Channel() when channel != null:
return channel(_that.channel,_that.postId);case LinkPlace_Join() when join != null:
return join(_that.channel,_that.postId);case LinkPlace_Person() when person != null:
return person(_that.person);case LinkPlace_Nowhere() when nowhere != null:
return nowhere(_that.reason);case _:
  return null;

}
}

}

/// @nodoc


class LinkPlace_Channel extends LinkPlace {
  const LinkPlace_Channel({required this.channel, required this.postId}): super._();
  

/// The channel.
 final  ChannelRow channel;
/// The message to show, or empty.
 final  String postId;

/// Create a copy of LinkPlace
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$LinkPlace_ChannelCopyWith<LinkPlace_Channel> get copyWith => _$LinkPlace_ChannelCopyWithImpl<LinkPlace_Channel>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is LinkPlace_Channel&&(identical(other.channel, channel) || other.channel == channel)&&(identical(other.postId, postId) || other.postId == postId));
}


@override
int get hashCode {
    return Object.hash(runtimeType,channel,postId);
}

@override
String toString() {
    return 'LinkPlace.channel(channel: $channel, postId: $postId)';
}


}

/// @nodoc
abstract mixin class $LinkPlace_ChannelCopyWith<$Res> implements $LinkPlaceCopyWith<$Res> {
  factory $LinkPlace_ChannelCopyWith(LinkPlace_Channel value, $Res Function(LinkPlace_Channel) _then) = _$LinkPlace_ChannelCopyWithImpl;
@useResult
$Res call({
 ChannelRow channel, String postId
});




}
/// @nodoc
class _$LinkPlace_ChannelCopyWithImpl<$Res>
    implements $LinkPlace_ChannelCopyWith<$Res> {
  _$LinkPlace_ChannelCopyWithImpl(this._self, this._then);

  final LinkPlace_Channel _self;
  final $Res Function(LinkPlace_Channel) _then;

/// Create a copy of LinkPlace
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? channel = null,Object? postId = null,}) {
  return _then(LinkPlace_Channel(
channel: null == channel ? _self.channel : channel // ignore: cast_nullable_to_non_nullable
as ChannelRow,postId: null == postId ? _self.postId : postId // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class LinkPlace_Join extends LinkPlace {
  const LinkPlace_Join({required this.channel, required this.postId}): super._();
  

/// The channel.
 final  ChannelRow channel;
/// The message to show after that, or empty.
 final  String postId;

/// Create a copy of LinkPlace
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$LinkPlace_JoinCopyWith<LinkPlace_Join> get copyWith => _$LinkPlace_JoinCopyWithImpl<LinkPlace_Join>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is LinkPlace_Join&&(identical(other.channel, channel) || other.channel == channel)&&(identical(other.postId, postId) || other.postId == postId));
}


@override
int get hashCode {
    return Object.hash(runtimeType,channel,postId);
}

@override
String toString() {
    return 'LinkPlace.join(channel: $channel, postId: $postId)';
}


}

/// @nodoc
abstract mixin class $LinkPlace_JoinCopyWith<$Res> implements $LinkPlaceCopyWith<$Res> {
  factory $LinkPlace_JoinCopyWith(LinkPlace_Join value, $Res Function(LinkPlace_Join) _then) = _$LinkPlace_JoinCopyWithImpl;
@useResult
$Res call({
 ChannelRow channel, String postId
});




}
/// @nodoc
class _$LinkPlace_JoinCopyWithImpl<$Res>
    implements $LinkPlace_JoinCopyWith<$Res> {
  _$LinkPlace_JoinCopyWithImpl(this._self, this._then);

  final LinkPlace_Join _self;
  final $Res Function(LinkPlace_Join) _then;

/// Create a copy of LinkPlace
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? channel = null,Object? postId = null,}) {
  return _then(LinkPlace_Join(
channel: null == channel ? _self.channel : channel // ignore: cast_nullable_to_non_nullable
as ChannelRow,postId: null == postId ? _self.postId : postId // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class LinkPlace_Person extends LinkPlace {
  const LinkPlace_Person({required this.person}): super._();
  

/// The person.
 final  PersonRow person;

/// Create a copy of LinkPlace
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$LinkPlace_PersonCopyWith<LinkPlace_Person> get copyWith => _$LinkPlace_PersonCopyWithImpl<LinkPlace_Person>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is LinkPlace_Person&&(identical(other.person, person) || other.person == person));
}


@override
int get hashCode {
    return Object.hash(runtimeType,person);
}

@override
String toString() {
    return 'LinkPlace.person(person: $person)';
}


}

/// @nodoc
abstract mixin class $LinkPlace_PersonCopyWith<$Res> implements $LinkPlaceCopyWith<$Res> {
  factory $LinkPlace_PersonCopyWith(LinkPlace_Person value, $Res Function(LinkPlace_Person) _then) = _$LinkPlace_PersonCopyWithImpl;
@useResult
$Res call({
 PersonRow person
});




}
/// @nodoc
class _$LinkPlace_PersonCopyWithImpl<$Res>
    implements $LinkPlace_PersonCopyWith<$Res> {
  _$LinkPlace_PersonCopyWithImpl(this._self, this._then);

  final LinkPlace_Person _self;
  final $Res Function(LinkPlace_Person) _then;

/// Create a copy of LinkPlace
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? person = null,}) {
  return _then(LinkPlace_Person(
person: null == person ? _self.person : person // ignore: cast_nullable_to_non_nullable
as PersonRow,
  ));
}


}

/// @nodoc


class LinkPlace_Nowhere extends LinkPlace {
  const LinkPlace_Nowhere({required this.reason}): super._();
  

/// Why.
 final  String reason;

/// Create a copy of LinkPlace
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$LinkPlace_NowhereCopyWith<LinkPlace_Nowhere> get copyWith => _$LinkPlace_NowhereCopyWithImpl<LinkPlace_Nowhere>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is LinkPlace_Nowhere&&(identical(other.reason, reason) || other.reason == reason));
}


@override
int get hashCode {
    return Object.hash(runtimeType,reason);
}

@override
String toString() {
    return 'LinkPlace.nowhere(reason: $reason)';
}


}

/// @nodoc
abstract mixin class $LinkPlace_NowhereCopyWith<$Res> implements $LinkPlaceCopyWith<$Res> {
  factory $LinkPlace_NowhereCopyWith(LinkPlace_Nowhere value, $Res Function(LinkPlace_Nowhere) _then) = _$LinkPlace_NowhereCopyWithImpl;
@useResult
$Res call({
 String reason
});




}
/// @nodoc
class _$LinkPlace_NowhereCopyWithImpl<$Res>
    implements $LinkPlace_NowhereCopyWith<$Res> {
  _$LinkPlace_NowhereCopyWithImpl(this._self, this._then);

  final LinkPlace_Nowhere _self;
  final $Res Function(LinkPlace_Nowhere) _then;

/// Create a copy of LinkPlace
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? reason = null,}) {
  return _then(LinkPlace_Nowhere(
reason: null == reason ? _self.reason : reason // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc
mixin _$LinkStep {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is LinkStep);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'LinkStep()';
}


}

/// @nodoc
class $LinkStepCopyWith<$Res>  {
$LinkStepCopyWith(LinkStep _, $Res Function(LinkStep) __);
}


/// Adds pattern-matching-related methods to [LinkStep].
extension LinkStepPatterns on LinkStep {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( LinkStep_Outside value)?  outside,TResult Function( LinkStep_Team value)?  team,TResult Function( LinkStep_Invite value)?  invite,TResult Function( LinkStep_Search value)?  search,TResult Function( LinkStep_Group value)?  group,TResult Function( LinkStep_Wait value)?  wait,TResult Function( LinkStep_Nothing value)?  nothing,required TResult orElse(),}){
final _that = this;
switch (_that) {
case LinkStep_Outside() when outside != null:
return outside(_that);case LinkStep_Team() when team != null:
return team(_that);case LinkStep_Invite() when invite != null:
return invite(_that);case LinkStep_Search() when search != null:
return search(_that);case LinkStep_Group() when group != null:
return group(_that);case LinkStep_Wait() when wait != null:
return wait(_that);case LinkStep_Nothing() when nothing != null:
return nothing(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( LinkStep_Outside value)  outside,required TResult Function( LinkStep_Team value)  team,required TResult Function( LinkStep_Invite value)  invite,required TResult Function( LinkStep_Search value)  search,required TResult Function( LinkStep_Group value)  group,required TResult Function( LinkStep_Wait value)  wait,required TResult Function( LinkStep_Nothing value)  nothing,}){
final _that = this;
switch (_that) {
case LinkStep_Outside():
return outside(_that);case LinkStep_Team():
return team(_that);case LinkStep_Invite():
return invite(_that);case LinkStep_Search():
return search(_that);case LinkStep_Group():
return group(_that);case LinkStep_Wait():
return wait(_that);case LinkStep_Nothing():
return nothing(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( LinkStep_Outside value)?  outside,TResult? Function( LinkStep_Team value)?  team,TResult? Function( LinkStep_Invite value)?  invite,TResult? Function( LinkStep_Search value)?  search,TResult? Function( LinkStep_Group value)?  group,TResult? Function( LinkStep_Wait value)?  wait,TResult? Function( LinkStep_Nothing value)?  nothing,}){
final _that = this;
switch (_that) {
case LinkStep_Outside() when outside != null:
return outside(_that);case LinkStep_Team() when team != null:
return team(_that);case LinkStep_Invite() when invite != null:
return invite(_that);case LinkStep_Search() when search != null:
return search(_that);case LinkStep_Group() when group != null:
return group(_that);case LinkStep_Wait() when wait != null:
return wait(_that);case LinkStep_Nothing() when nothing != null:
return nothing(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( bool ask)?  outside,TResult Function( String teamId,  bool threads)?  team,TResult Function()?  invite,TResult Function( String terms)?  search,TResult Function( GroupRow group)?  group,TResult Function()?  wait,TResult Function()?  nothing,required TResult orElse(),}) {final _that = this;
switch (_that) {
case LinkStep_Outside() when outside != null:
return outside(_that.ask);case LinkStep_Team() when team != null:
return team(_that.teamId,_that.threads);case LinkStep_Invite() when invite != null:
return invite();case LinkStep_Search() when search != null:
return search(_that.terms);case LinkStep_Group() when group != null:
return group(_that.group);case LinkStep_Wait() when wait != null:
return wait();case LinkStep_Nothing() when nothing != null:
return nothing();case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( bool ask)  outside,required TResult Function( String teamId,  bool threads)  team,required TResult Function()  invite,required TResult Function( String terms)  search,required TResult Function( GroupRow group)  group,required TResult Function()  wait,required TResult Function()  nothing,}) {final _that = this;
switch (_that) {
case LinkStep_Outside():
return outside(_that.ask);case LinkStep_Team():
return team(_that.teamId,_that.threads);case LinkStep_Invite():
return invite();case LinkStep_Search():
return search(_that.terms);case LinkStep_Group():
return group(_that.group);case LinkStep_Wait():
return wait();case LinkStep_Nothing():
return nothing();}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( bool ask)?  outside,TResult? Function( String teamId,  bool threads)?  team,TResult? Function()?  invite,TResult? Function( String terms)?  search,TResult? Function( GroupRow group)?  group,TResult? Function()?  wait,TResult? Function()?  nothing,}) {final _that = this;
switch (_that) {
case LinkStep_Outside() when outside != null:
return outside(_that.ask);case LinkStep_Team() when team != null:
return team(_that.teamId,_that.threads);case LinkStep_Invite() when invite != null:
return invite();case LinkStep_Search() when search != null:
return search(_that.terms);case LinkStep_Group() when group != null:
return group(_that.group);case LinkStep_Wait() when wait != null:
return wait();case LinkStep_Nothing() when nothing != null:
return nothing();case _:
  return null;

}
}

}

/// @nodoc


class LinkStep_Outside extends LinkStep {
  const LinkStep_Outside({required this.ask}): super._();
  

/// Ask first: it is no web page, so it may start another app.
 final  bool ask;

/// Create a copy of LinkStep
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$LinkStep_OutsideCopyWith<LinkStep_Outside> get copyWith => _$LinkStep_OutsideCopyWithImpl<LinkStep_Outside>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is LinkStep_Outside&&(identical(other.ask, ask) || other.ask == ask));
}


@override
int get hashCode {
    return Object.hash(runtimeType,ask);
}

@override
String toString() {
    return 'LinkStep.outside(ask: $ask)';
}


}

/// @nodoc
abstract mixin class $LinkStep_OutsideCopyWith<$Res> implements $LinkStepCopyWith<$Res> {
  factory $LinkStep_OutsideCopyWith(LinkStep_Outside value, $Res Function(LinkStep_Outside) _then) = _$LinkStep_OutsideCopyWithImpl;
@useResult
$Res call({
 bool ask
});




}
/// @nodoc
class _$LinkStep_OutsideCopyWithImpl<$Res>
    implements $LinkStep_OutsideCopyWith<$Res> {
  _$LinkStep_OutsideCopyWithImpl(this._self, this._then);

  final LinkStep_Outside _self;
  final $Res Function(LinkStep_Outside) _then;

/// Create a copy of LinkStep
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? ask = null,}) {
  return _then(LinkStep_Outside(
ask: null == ask ? _self.ask : ask // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class LinkStep_Team extends LinkStep {
  const LinkStep_Team({required this.teamId, required this.threads}): super._();
  

/// The team.
 final  String teamId;
/// Its threads.
 final  bool threads;

/// Create a copy of LinkStep
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$LinkStep_TeamCopyWith<LinkStep_Team> get copyWith => _$LinkStep_TeamCopyWithImpl<LinkStep_Team>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is LinkStep_Team&&(identical(other.teamId, teamId) || other.teamId == teamId)&&(identical(other.threads, threads) || other.threads == threads));
}


@override
int get hashCode {
    return Object.hash(runtimeType,teamId,threads);
}

@override
String toString() {
    return 'LinkStep.team(teamId: $teamId, threads: $threads)';
}


}

/// @nodoc
abstract mixin class $LinkStep_TeamCopyWith<$Res> implements $LinkStepCopyWith<$Res> {
  factory $LinkStep_TeamCopyWith(LinkStep_Team value, $Res Function(LinkStep_Team) _then) = _$LinkStep_TeamCopyWithImpl;
@useResult
$Res call({
 String teamId, bool threads
});




}
/// @nodoc
class _$LinkStep_TeamCopyWithImpl<$Res>
    implements $LinkStep_TeamCopyWith<$Res> {
  _$LinkStep_TeamCopyWithImpl(this._self, this._then);

  final LinkStep_Team _self;
  final $Res Function(LinkStep_Team) _then;

/// Create a copy of LinkStep
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? teamId = null,Object? threads = null,}) {
  return _then(LinkStep_Team(
teamId: null == teamId ? _self.teamId : teamId // ignore: cast_nullable_to_non_nullable
as String,threads: null == threads ? _self.threads : threads // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class LinkStep_Invite extends LinkStep {
  const LinkStep_Invite(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is LinkStep_Invite);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'LinkStep.invite()';
}


}




/// @nodoc


class LinkStep_Search extends LinkStep {
  const LinkStep_Search({required this.terms}): super._();
  

/// What to search for.
 final  String terms;

/// Create a copy of LinkStep
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$LinkStep_SearchCopyWith<LinkStep_Search> get copyWith => _$LinkStep_SearchCopyWithImpl<LinkStep_Search>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is LinkStep_Search&&(identical(other.terms, terms) || other.terms == terms));
}


@override
int get hashCode {
    return Object.hash(runtimeType,terms);
}

@override
String toString() {
    return 'LinkStep.search(terms: $terms)';
}


}

/// @nodoc
abstract mixin class $LinkStep_SearchCopyWith<$Res> implements $LinkStepCopyWith<$Res> {
  factory $LinkStep_SearchCopyWith(LinkStep_Search value, $Res Function(LinkStep_Search) _then) = _$LinkStep_SearchCopyWithImpl;
@useResult
$Res call({
 String terms
});




}
/// @nodoc
class _$LinkStep_SearchCopyWithImpl<$Res>
    implements $LinkStep_SearchCopyWith<$Res> {
  _$LinkStep_SearchCopyWithImpl(this._self, this._then);

  final LinkStep_Search _self;
  final $Res Function(LinkStep_Search) _then;

/// Create a copy of LinkStep
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? terms = null,}) {
  return _then(LinkStep_Search(
terms: null == terms ? _self.terms : terms // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class LinkStep_Group extends LinkStep {
  const LinkStep_Group({required this.group}): super._();
  

/// The group.
 final  GroupRow group;

/// Create a copy of LinkStep
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$LinkStep_GroupCopyWith<LinkStep_Group> get copyWith => _$LinkStep_GroupCopyWithImpl<LinkStep_Group>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is LinkStep_Group&&(identical(other.group, group) || other.group == group));
}


@override
int get hashCode {
    return Object.hash(runtimeType,group);
}

@override
String toString() {
    return 'LinkStep.group(group: $group)';
}


}

/// @nodoc
abstract mixin class $LinkStep_GroupCopyWith<$Res> implements $LinkStepCopyWith<$Res> {
  factory $LinkStep_GroupCopyWith(LinkStep_Group value, $Res Function(LinkStep_Group) _then) = _$LinkStep_GroupCopyWithImpl;
@useResult
$Res call({
 GroupRow group
});




}
/// @nodoc
class _$LinkStep_GroupCopyWithImpl<$Res>
    implements $LinkStep_GroupCopyWith<$Res> {
  _$LinkStep_GroupCopyWithImpl(this._self, this._then);

  final LinkStep_Group _self;
  final $Res Function(LinkStep_Group) _then;

/// Create a copy of LinkStep
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? group = null,}) {
  return _then(LinkStep_Group(
group: null == group ? _self.group : group // ignore: cast_nullable_to_non_nullable
as GroupRow,
  ));
}


}

/// @nodoc


class LinkStep_Wait extends LinkStep {
  const LinkStep_Wait(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is LinkStep_Wait);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'LinkStep.wait()';
}


}




/// @nodoc


class LinkStep_Nothing extends LinkStep {
  const LinkStep_Nothing(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is LinkStep_Nothing);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'LinkStep.nothing()';
}


}




/// @nodoc
mixin _$MyNotifyChange {

 Object get field0;



@override
bool operator ==(Object other) {
  final _this = this as MyNotifyChange;
  return identical(this, other) || (other.runtimeType == runtimeType&&other is MyNotifyChange&&const DeepCollectionEquality().equals(other.field0, _this.field0));
}


@override
int get hashCode {
  final _this = this as MyNotifyChange;
  return Object.hash(runtimeType,const DeepCollectionEquality().hash(_this.field0));
}

@override
String toString() {
  final _this = this as MyNotifyChange;
  return 'MyNotifyChange(field0: ${_this.field0})';
}


}

/// @nodoc
class $MyNotifyChangeCopyWith<$Res>  {
$MyNotifyChangeCopyWith(MyNotifyChange _, $Res Function(MyNotifyChange) __);
}


/// Adds pattern-matching-related methods to [MyNotifyChange].
extension MyNotifyChangePatterns on MyNotifyChange {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( MyNotifyChange_Level value)?  level,TResult Function( MyNotifyChange_When value)?  when,TResult Function( MyNotifyChange_Replies value)?  replies,TResult Function( MyNotifyChange_FirstName value)?  firstName,TResult Function( MyNotifyChange_Everyone value)?  everyone,TResult Function( MyNotifyChange_AddKeywords value)?  addKeywords,TResult Function( MyNotifyChange_RemoveKeyword value)?  removeKeyword,TResult Function( MyNotifyChange_Email value)?  email,TResult Function( MyNotifyChange_EmailReplies value)?  emailReplies,TResult Function( MyNotifyChange_AutoReply value)?  autoReply,required TResult orElse(),}){
final _that = this;
switch (_that) {
case MyNotifyChange_Level() when level != null:
return level(_that);case MyNotifyChange_When() when when != null:
return when(_that);case MyNotifyChange_Replies() when replies != null:
return replies(_that);case MyNotifyChange_FirstName() when firstName != null:
return firstName(_that);case MyNotifyChange_Everyone() when everyone != null:
return everyone(_that);case MyNotifyChange_AddKeywords() when addKeywords != null:
return addKeywords(_that);case MyNotifyChange_RemoveKeyword() when removeKeyword != null:
return removeKeyword(_that);case MyNotifyChange_Email() when email != null:
return email(_that);case MyNotifyChange_EmailReplies() when emailReplies != null:
return emailReplies(_that);case MyNotifyChange_AutoReply() when autoReply != null:
return autoReply(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( MyNotifyChange_Level value)  level,required TResult Function( MyNotifyChange_When value)  when,required TResult Function( MyNotifyChange_Replies value)  replies,required TResult Function( MyNotifyChange_FirstName value)  firstName,required TResult Function( MyNotifyChange_Everyone value)  everyone,required TResult Function( MyNotifyChange_AddKeywords value)  addKeywords,required TResult Function( MyNotifyChange_RemoveKeyword value)  removeKeyword,required TResult Function( MyNotifyChange_Email value)  email,required TResult Function( MyNotifyChange_EmailReplies value)  emailReplies,required TResult Function( MyNotifyChange_AutoReply value)  autoReply,}){
final _that = this;
switch (_that) {
case MyNotifyChange_Level():
return level(_that);case MyNotifyChange_When():
return when(_that);case MyNotifyChange_Replies():
return replies(_that);case MyNotifyChange_FirstName():
return firstName(_that);case MyNotifyChange_Everyone():
return everyone(_that);case MyNotifyChange_AddKeywords():
return addKeywords(_that);case MyNotifyChange_RemoveKeyword():
return removeKeyword(_that);case MyNotifyChange_Email():
return email(_that);case MyNotifyChange_EmailReplies():
return emailReplies(_that);case MyNotifyChange_AutoReply():
return autoReply(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( MyNotifyChange_Level value)?  level,TResult? Function( MyNotifyChange_When value)?  when,TResult? Function( MyNotifyChange_Replies value)?  replies,TResult? Function( MyNotifyChange_FirstName value)?  firstName,TResult? Function( MyNotifyChange_Everyone value)?  everyone,TResult? Function( MyNotifyChange_AddKeywords value)?  addKeywords,TResult? Function( MyNotifyChange_RemoveKeyword value)?  removeKeyword,TResult? Function( MyNotifyChange_Email value)?  email,TResult? Function( MyNotifyChange_EmailReplies value)?  emailReplies,TResult? Function( MyNotifyChange_AutoReply value)?  autoReply,}){
final _that = this;
switch (_that) {
case MyNotifyChange_Level() when level != null:
return level(_that);case MyNotifyChange_When() when when != null:
return when(_that);case MyNotifyChange_Replies() when replies != null:
return replies(_that);case MyNotifyChange_FirstName() when firstName != null:
return firstName(_that);case MyNotifyChange_Everyone() when everyone != null:
return everyone(_that);case MyNotifyChange_AddKeywords() when addKeywords != null:
return addKeywords(_that);case MyNotifyChange_RemoveKeyword() when removeKeyword != null:
return removeKeyword(_that);case MyNotifyChange_Email() when email != null:
return email(_that);case MyNotifyChange_EmailReplies() when emailReplies != null:
return emailReplies(_that);case MyNotifyChange_AutoReply() when autoReply != null:
return autoReply(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( NotifyLevel field0)?  level,TResult Function( NotifyWhen field0)?  when,TResult Function( bool field0)?  replies,TResult Function( bool field0)?  firstName,TResult Function( bool field0)?  everyone,TResult Function( String field0)?  addKeywords,TResult Function( String field0)?  removeKeyword,TResult Function( bool field0)?  email,TResult Function( bool field0)?  emailReplies,TResult Function( AutoReply field0)?  autoReply,required TResult orElse(),}) {final _that = this;
switch (_that) {
case MyNotifyChange_Level() when level != null:
return level(_that.field0);case MyNotifyChange_When() when when != null:
return when(_that.field0);case MyNotifyChange_Replies() when replies != null:
return replies(_that.field0);case MyNotifyChange_FirstName() when firstName != null:
return firstName(_that.field0);case MyNotifyChange_Everyone() when everyone != null:
return everyone(_that.field0);case MyNotifyChange_AddKeywords() when addKeywords != null:
return addKeywords(_that.field0);case MyNotifyChange_RemoveKeyword() when removeKeyword != null:
return removeKeyword(_that.field0);case MyNotifyChange_Email() when email != null:
return email(_that.field0);case MyNotifyChange_EmailReplies() when emailReplies != null:
return emailReplies(_that.field0);case MyNotifyChange_AutoReply() when autoReply != null:
return autoReply(_that.field0);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( NotifyLevel field0)  level,required TResult Function( NotifyWhen field0)  when,required TResult Function( bool field0)  replies,required TResult Function( bool field0)  firstName,required TResult Function( bool field0)  everyone,required TResult Function( String field0)  addKeywords,required TResult Function( String field0)  removeKeyword,required TResult Function( bool field0)  email,required TResult Function( bool field0)  emailReplies,required TResult Function( AutoReply field0)  autoReply,}) {final _that = this;
switch (_that) {
case MyNotifyChange_Level():
return level(_that.field0);case MyNotifyChange_When():
return when(_that.field0);case MyNotifyChange_Replies():
return replies(_that.field0);case MyNotifyChange_FirstName():
return firstName(_that.field0);case MyNotifyChange_Everyone():
return everyone(_that.field0);case MyNotifyChange_AddKeywords():
return addKeywords(_that.field0);case MyNotifyChange_RemoveKeyword():
return removeKeyword(_that.field0);case MyNotifyChange_Email():
return email(_that.field0);case MyNotifyChange_EmailReplies():
return emailReplies(_that.field0);case MyNotifyChange_AutoReply():
return autoReply(_that.field0);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( NotifyLevel field0)?  level,TResult? Function( NotifyWhen field0)?  when,TResult? Function( bool field0)?  replies,TResult? Function( bool field0)?  firstName,TResult? Function( bool field0)?  everyone,TResult? Function( String field0)?  addKeywords,TResult? Function( String field0)?  removeKeyword,TResult? Function( bool field0)?  email,TResult? Function( bool field0)?  emailReplies,TResult? Function( AutoReply field0)?  autoReply,}) {final _that = this;
switch (_that) {
case MyNotifyChange_Level() when level != null:
return level(_that.field0);case MyNotifyChange_When() when when != null:
return when(_that.field0);case MyNotifyChange_Replies() when replies != null:
return replies(_that.field0);case MyNotifyChange_FirstName() when firstName != null:
return firstName(_that.field0);case MyNotifyChange_Everyone() when everyone != null:
return everyone(_that.field0);case MyNotifyChange_AddKeywords() when addKeywords != null:
return addKeywords(_that.field0);case MyNotifyChange_RemoveKeyword() when removeKeyword != null:
return removeKeyword(_that.field0);case MyNotifyChange_Email() when email != null:
return email(_that.field0);case MyNotifyChange_EmailReplies() when emailReplies != null:
return emailReplies(_that.field0);case MyNotifyChange_AutoReply() when autoReply != null:
return autoReply(_that.field0);case _:
  return null;

}
}

}

/// @nodoc


class MyNotifyChange_Level extends MyNotifyChange {
  const MyNotifyChange_Level(this.field0): super._();
  

@override final  NotifyLevel field0;

/// Create a copy of MyNotifyChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$MyNotifyChange_LevelCopyWith<MyNotifyChange_Level> get copyWith => _$MyNotifyChange_LevelCopyWithImpl<MyNotifyChange_Level>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MyNotifyChange_Level&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode {
    return Object.hash(runtimeType,field0);
}

@override
String toString() {
    return 'MyNotifyChange.level(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $MyNotifyChange_LevelCopyWith<$Res> implements $MyNotifyChangeCopyWith<$Res> {
  factory $MyNotifyChange_LevelCopyWith(MyNotifyChange_Level value, $Res Function(MyNotifyChange_Level) _then) = _$MyNotifyChange_LevelCopyWithImpl;
@useResult
$Res call({
 NotifyLevel field0
});




}
/// @nodoc
class _$MyNotifyChange_LevelCopyWithImpl<$Res>
    implements $MyNotifyChange_LevelCopyWith<$Res> {
  _$MyNotifyChange_LevelCopyWithImpl(this._self, this._then);

  final MyNotifyChange_Level _self;
  final $Res Function(MyNotifyChange_Level) _then;

/// Create a copy of MyNotifyChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(MyNotifyChange_Level(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as NotifyLevel,
  ));
}


}

/// @nodoc


class MyNotifyChange_When extends MyNotifyChange {
  const MyNotifyChange_When(this.field0): super._();
  

@override final  NotifyWhen field0;

/// Create a copy of MyNotifyChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$MyNotifyChange_WhenCopyWith<MyNotifyChange_When> get copyWith => _$MyNotifyChange_WhenCopyWithImpl<MyNotifyChange_When>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MyNotifyChange_When&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode {
    return Object.hash(runtimeType,field0);
}

@override
String toString() {
    return 'MyNotifyChange.when(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $MyNotifyChange_WhenCopyWith<$Res> implements $MyNotifyChangeCopyWith<$Res> {
  factory $MyNotifyChange_WhenCopyWith(MyNotifyChange_When value, $Res Function(MyNotifyChange_When) _then) = _$MyNotifyChange_WhenCopyWithImpl;
@useResult
$Res call({
 NotifyWhen field0
});




}
/// @nodoc
class _$MyNotifyChange_WhenCopyWithImpl<$Res>
    implements $MyNotifyChange_WhenCopyWith<$Res> {
  _$MyNotifyChange_WhenCopyWithImpl(this._self, this._then);

  final MyNotifyChange_When _self;
  final $Res Function(MyNotifyChange_When) _then;

/// Create a copy of MyNotifyChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(MyNotifyChange_When(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as NotifyWhen,
  ));
}


}

/// @nodoc


class MyNotifyChange_Replies extends MyNotifyChange {
  const MyNotifyChange_Replies(this.field0): super._();
  

@override final  bool field0;

/// Create a copy of MyNotifyChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$MyNotifyChange_RepliesCopyWith<MyNotifyChange_Replies> get copyWith => _$MyNotifyChange_RepliesCopyWithImpl<MyNotifyChange_Replies>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MyNotifyChange_Replies&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode {
    return Object.hash(runtimeType,field0);
}

@override
String toString() {
    return 'MyNotifyChange.replies(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $MyNotifyChange_RepliesCopyWith<$Res> implements $MyNotifyChangeCopyWith<$Res> {
  factory $MyNotifyChange_RepliesCopyWith(MyNotifyChange_Replies value, $Res Function(MyNotifyChange_Replies) _then) = _$MyNotifyChange_RepliesCopyWithImpl;
@useResult
$Res call({
 bool field0
});




}
/// @nodoc
class _$MyNotifyChange_RepliesCopyWithImpl<$Res>
    implements $MyNotifyChange_RepliesCopyWith<$Res> {
  _$MyNotifyChange_RepliesCopyWithImpl(this._self, this._then);

  final MyNotifyChange_Replies _self;
  final $Res Function(MyNotifyChange_Replies) _then;

/// Create a copy of MyNotifyChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(MyNotifyChange_Replies(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class MyNotifyChange_FirstName extends MyNotifyChange {
  const MyNotifyChange_FirstName(this.field0): super._();
  

@override final  bool field0;

/// Create a copy of MyNotifyChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$MyNotifyChange_FirstNameCopyWith<MyNotifyChange_FirstName> get copyWith => _$MyNotifyChange_FirstNameCopyWithImpl<MyNotifyChange_FirstName>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MyNotifyChange_FirstName&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode {
    return Object.hash(runtimeType,field0);
}

@override
String toString() {
    return 'MyNotifyChange.firstName(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $MyNotifyChange_FirstNameCopyWith<$Res> implements $MyNotifyChangeCopyWith<$Res> {
  factory $MyNotifyChange_FirstNameCopyWith(MyNotifyChange_FirstName value, $Res Function(MyNotifyChange_FirstName) _then) = _$MyNotifyChange_FirstNameCopyWithImpl;
@useResult
$Res call({
 bool field0
});




}
/// @nodoc
class _$MyNotifyChange_FirstNameCopyWithImpl<$Res>
    implements $MyNotifyChange_FirstNameCopyWith<$Res> {
  _$MyNotifyChange_FirstNameCopyWithImpl(this._self, this._then);

  final MyNotifyChange_FirstName _self;
  final $Res Function(MyNotifyChange_FirstName) _then;

/// Create a copy of MyNotifyChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(MyNotifyChange_FirstName(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class MyNotifyChange_Everyone extends MyNotifyChange {
  const MyNotifyChange_Everyone(this.field0): super._();
  

@override final  bool field0;

/// Create a copy of MyNotifyChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$MyNotifyChange_EveryoneCopyWith<MyNotifyChange_Everyone> get copyWith => _$MyNotifyChange_EveryoneCopyWithImpl<MyNotifyChange_Everyone>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MyNotifyChange_Everyone&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode {
    return Object.hash(runtimeType,field0);
}

@override
String toString() {
    return 'MyNotifyChange.everyone(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $MyNotifyChange_EveryoneCopyWith<$Res> implements $MyNotifyChangeCopyWith<$Res> {
  factory $MyNotifyChange_EveryoneCopyWith(MyNotifyChange_Everyone value, $Res Function(MyNotifyChange_Everyone) _then) = _$MyNotifyChange_EveryoneCopyWithImpl;
@useResult
$Res call({
 bool field0
});




}
/// @nodoc
class _$MyNotifyChange_EveryoneCopyWithImpl<$Res>
    implements $MyNotifyChange_EveryoneCopyWith<$Res> {
  _$MyNotifyChange_EveryoneCopyWithImpl(this._self, this._then);

  final MyNotifyChange_Everyone _self;
  final $Res Function(MyNotifyChange_Everyone) _then;

/// Create a copy of MyNotifyChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(MyNotifyChange_Everyone(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class MyNotifyChange_AddKeywords extends MyNotifyChange {
  const MyNotifyChange_AddKeywords(this.field0): super._();
  

@override final  String field0;

/// Create a copy of MyNotifyChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$MyNotifyChange_AddKeywordsCopyWith<MyNotifyChange_AddKeywords> get copyWith => _$MyNotifyChange_AddKeywordsCopyWithImpl<MyNotifyChange_AddKeywords>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MyNotifyChange_AddKeywords&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode {
    return Object.hash(runtimeType,field0);
}

@override
String toString() {
    return 'MyNotifyChange.addKeywords(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $MyNotifyChange_AddKeywordsCopyWith<$Res> implements $MyNotifyChangeCopyWith<$Res> {
  factory $MyNotifyChange_AddKeywordsCopyWith(MyNotifyChange_AddKeywords value, $Res Function(MyNotifyChange_AddKeywords) _then) = _$MyNotifyChange_AddKeywordsCopyWithImpl;
@useResult
$Res call({
 String field0
});




}
/// @nodoc
class _$MyNotifyChange_AddKeywordsCopyWithImpl<$Res>
    implements $MyNotifyChange_AddKeywordsCopyWith<$Res> {
  _$MyNotifyChange_AddKeywordsCopyWithImpl(this._self, this._then);

  final MyNotifyChange_AddKeywords _self;
  final $Res Function(MyNotifyChange_AddKeywords) _then;

/// Create a copy of MyNotifyChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(MyNotifyChange_AddKeywords(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class MyNotifyChange_RemoveKeyword extends MyNotifyChange {
  const MyNotifyChange_RemoveKeyword(this.field0): super._();
  

@override final  String field0;

/// Create a copy of MyNotifyChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$MyNotifyChange_RemoveKeywordCopyWith<MyNotifyChange_RemoveKeyword> get copyWith => _$MyNotifyChange_RemoveKeywordCopyWithImpl<MyNotifyChange_RemoveKeyword>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MyNotifyChange_RemoveKeyword&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode {
    return Object.hash(runtimeType,field0);
}

@override
String toString() {
    return 'MyNotifyChange.removeKeyword(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $MyNotifyChange_RemoveKeywordCopyWith<$Res> implements $MyNotifyChangeCopyWith<$Res> {
  factory $MyNotifyChange_RemoveKeywordCopyWith(MyNotifyChange_RemoveKeyword value, $Res Function(MyNotifyChange_RemoveKeyword) _then) = _$MyNotifyChange_RemoveKeywordCopyWithImpl;
@useResult
$Res call({
 String field0
});




}
/// @nodoc
class _$MyNotifyChange_RemoveKeywordCopyWithImpl<$Res>
    implements $MyNotifyChange_RemoveKeywordCopyWith<$Res> {
  _$MyNotifyChange_RemoveKeywordCopyWithImpl(this._self, this._then);

  final MyNotifyChange_RemoveKeyword _self;
  final $Res Function(MyNotifyChange_RemoveKeyword) _then;

/// Create a copy of MyNotifyChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(MyNotifyChange_RemoveKeyword(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class MyNotifyChange_Email extends MyNotifyChange {
  const MyNotifyChange_Email(this.field0): super._();
  

@override final  bool field0;

/// Create a copy of MyNotifyChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$MyNotifyChange_EmailCopyWith<MyNotifyChange_Email> get copyWith => _$MyNotifyChange_EmailCopyWithImpl<MyNotifyChange_Email>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MyNotifyChange_Email&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode {
    return Object.hash(runtimeType,field0);
}

@override
String toString() {
    return 'MyNotifyChange.email(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $MyNotifyChange_EmailCopyWith<$Res> implements $MyNotifyChangeCopyWith<$Res> {
  factory $MyNotifyChange_EmailCopyWith(MyNotifyChange_Email value, $Res Function(MyNotifyChange_Email) _then) = _$MyNotifyChange_EmailCopyWithImpl;
@useResult
$Res call({
 bool field0
});




}
/// @nodoc
class _$MyNotifyChange_EmailCopyWithImpl<$Res>
    implements $MyNotifyChange_EmailCopyWith<$Res> {
  _$MyNotifyChange_EmailCopyWithImpl(this._self, this._then);

  final MyNotifyChange_Email _self;
  final $Res Function(MyNotifyChange_Email) _then;

/// Create a copy of MyNotifyChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(MyNotifyChange_Email(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class MyNotifyChange_EmailReplies extends MyNotifyChange {
  const MyNotifyChange_EmailReplies(this.field0): super._();
  

@override final  bool field0;

/// Create a copy of MyNotifyChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$MyNotifyChange_EmailRepliesCopyWith<MyNotifyChange_EmailReplies> get copyWith => _$MyNotifyChange_EmailRepliesCopyWithImpl<MyNotifyChange_EmailReplies>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MyNotifyChange_EmailReplies&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode {
    return Object.hash(runtimeType,field0);
}

@override
String toString() {
    return 'MyNotifyChange.emailReplies(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $MyNotifyChange_EmailRepliesCopyWith<$Res> implements $MyNotifyChangeCopyWith<$Res> {
  factory $MyNotifyChange_EmailRepliesCopyWith(MyNotifyChange_EmailReplies value, $Res Function(MyNotifyChange_EmailReplies) _then) = _$MyNotifyChange_EmailRepliesCopyWithImpl;
@useResult
$Res call({
 bool field0
});




}
/// @nodoc
class _$MyNotifyChange_EmailRepliesCopyWithImpl<$Res>
    implements $MyNotifyChange_EmailRepliesCopyWith<$Res> {
  _$MyNotifyChange_EmailRepliesCopyWithImpl(this._self, this._then);

  final MyNotifyChange_EmailReplies _self;
  final $Res Function(MyNotifyChange_EmailReplies) _then;

/// Create a copy of MyNotifyChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(MyNotifyChange_EmailReplies(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class MyNotifyChange_AutoReply extends MyNotifyChange {
  const MyNotifyChange_AutoReply(this.field0): super._();
  

@override final  AutoReply field0;

/// Create a copy of MyNotifyChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$MyNotifyChange_AutoReplyCopyWith<MyNotifyChange_AutoReply> get copyWith => _$MyNotifyChange_AutoReplyCopyWithImpl<MyNotifyChange_AutoReply>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MyNotifyChange_AutoReply&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode {
    return Object.hash(runtimeType,field0);
}

@override
String toString() {
    return 'MyNotifyChange.autoReply(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $MyNotifyChange_AutoReplyCopyWith<$Res> implements $MyNotifyChangeCopyWith<$Res> {
  factory $MyNotifyChange_AutoReplyCopyWith(MyNotifyChange_AutoReply value, $Res Function(MyNotifyChange_AutoReply) _then) = _$MyNotifyChange_AutoReplyCopyWithImpl;
@useResult
$Res call({
 AutoReply field0
});




}
/// @nodoc
class _$MyNotifyChange_AutoReplyCopyWithImpl<$Res>
    implements $MyNotifyChange_AutoReplyCopyWith<$Res> {
  _$MyNotifyChange_AutoReplyCopyWithImpl(this._self, this._then);

  final MyNotifyChange_AutoReply _self;
  final $Res Function(MyNotifyChange_AutoReply) _then;

/// Create a copy of MyNotifyChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(MyNotifyChange_AutoReply(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as AutoReply,
  ));
}


}

/// @nodoc
mixin _$NotifyChange {

 Object? get field0;



@override
bool operator ==(Object other) {
  final _this = this as NotifyChange;
  return identical(this, other) || (other.runtimeType == runtimeType&&other is NotifyChange&&const DeepCollectionEquality().equals(other.field0, _this.field0));
}


@override
int get hashCode {
  final _this = this as NotifyChange;
  return Object.hash(runtimeType,const DeepCollectionEquality().hash(_this.field0));
}

@override
String toString() {
  final _this = this as NotifyChange;
  return 'NotifyChange(field0: ${_this.field0})';
}


}

/// @nodoc
class $NotifyChangeCopyWith<$Res>  {
$NotifyChangeCopyWith(NotifyChange _, $Res Function(NotifyChange) __);
}


/// Adds pattern-matching-related methods to [NotifyChange].
extension NotifyChangePatterns on NotifyChange {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( NotifyChange_Level value)?  level,TResult Function( NotifyChange_Replies value)?  replies,TResult Function( NotifyChange_IgnoreEveryone value)?  ignoreEveryone,TResult Function( NotifyChange_FollowThreads value)?  followThreads,required TResult orElse(),}){
final _that = this;
switch (_that) {
case NotifyChange_Level() when level != null:
return level(_that);case NotifyChange_Replies() when replies != null:
return replies(_that);case NotifyChange_IgnoreEveryone() when ignoreEveryone != null:
return ignoreEveryone(_that);case NotifyChange_FollowThreads() when followThreads != null:
return followThreads(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( NotifyChange_Level value)  level,required TResult Function( NotifyChange_Replies value)  replies,required TResult Function( NotifyChange_IgnoreEveryone value)  ignoreEveryone,required TResult Function( NotifyChange_FollowThreads value)  followThreads,}){
final _that = this;
switch (_that) {
case NotifyChange_Level():
return level(_that);case NotifyChange_Replies():
return replies(_that);case NotifyChange_IgnoreEveryone():
return ignoreEveryone(_that);case NotifyChange_FollowThreads():
return followThreads(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( NotifyChange_Level value)?  level,TResult? Function( NotifyChange_Replies value)?  replies,TResult? Function( NotifyChange_IgnoreEveryone value)?  ignoreEveryone,TResult? Function( NotifyChange_FollowThreads value)?  followThreads,}){
final _that = this;
switch (_that) {
case NotifyChange_Level() when level != null:
return level(_that);case NotifyChange_Replies() when replies != null:
return replies(_that);case NotifyChange_IgnoreEveryone() when ignoreEveryone != null:
return ignoreEveryone(_that);case NotifyChange_FollowThreads() when followThreads != null:
return followThreads(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( NotifyLevel? field0)?  level,TResult Function( bool field0)?  replies,TResult Function( bool field0)?  ignoreEveryone,TResult Function( bool field0)?  followThreads,required TResult orElse(),}) {final _that = this;
switch (_that) {
case NotifyChange_Level() when level != null:
return level(_that.field0);case NotifyChange_Replies() when replies != null:
return replies(_that.field0);case NotifyChange_IgnoreEveryone() when ignoreEveryone != null:
return ignoreEveryone(_that.field0);case NotifyChange_FollowThreads() when followThreads != null:
return followThreads(_that.field0);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( NotifyLevel? field0)  level,required TResult Function( bool field0)  replies,required TResult Function( bool field0)  ignoreEveryone,required TResult Function( bool field0)  followThreads,}) {final _that = this;
switch (_that) {
case NotifyChange_Level():
return level(_that.field0);case NotifyChange_Replies():
return replies(_that.field0);case NotifyChange_IgnoreEveryone():
return ignoreEveryone(_that.field0);case NotifyChange_FollowThreads():
return followThreads(_that.field0);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( NotifyLevel? field0)?  level,TResult? Function( bool field0)?  replies,TResult? Function( bool field0)?  ignoreEveryone,TResult? Function( bool field0)?  followThreads,}) {final _that = this;
switch (_that) {
case NotifyChange_Level() when level != null:
return level(_that.field0);case NotifyChange_Replies() when replies != null:
return replies(_that.field0);case NotifyChange_IgnoreEveryone() when ignoreEveryone != null:
return ignoreEveryone(_that.field0);case NotifyChange_FollowThreads() when followThreads != null:
return followThreads(_that.field0);case _:
  return null;

}
}

}

/// @nodoc


class NotifyChange_Level extends NotifyChange {
  const NotifyChange_Level([this.field0]): super._();
  

@override final  NotifyLevel? field0;

/// Create a copy of NotifyChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$NotifyChange_LevelCopyWith<NotifyChange_Level> get copyWith => _$NotifyChange_LevelCopyWithImpl<NotifyChange_Level>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is NotifyChange_Level&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode {
    return Object.hash(runtimeType,field0);
}

@override
String toString() {
    return 'NotifyChange.level(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $NotifyChange_LevelCopyWith<$Res> implements $NotifyChangeCopyWith<$Res> {
  factory $NotifyChange_LevelCopyWith(NotifyChange_Level value, $Res Function(NotifyChange_Level) _then) = _$NotifyChange_LevelCopyWithImpl;
@useResult
$Res call({
 NotifyLevel? field0
});




}
/// @nodoc
class _$NotifyChange_LevelCopyWithImpl<$Res>
    implements $NotifyChange_LevelCopyWith<$Res> {
  _$NotifyChange_LevelCopyWithImpl(this._self, this._then);

  final NotifyChange_Level _self;
  final $Res Function(NotifyChange_Level) _then;

/// Create a copy of NotifyChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = freezed,}) {
  return _then(NotifyChange_Level(
freezed == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as NotifyLevel?,
  ));
}


}

/// @nodoc


class NotifyChange_Replies extends NotifyChange {
  const NotifyChange_Replies(this.field0): super._();
  

@override final  bool field0;

/// Create a copy of NotifyChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$NotifyChange_RepliesCopyWith<NotifyChange_Replies> get copyWith => _$NotifyChange_RepliesCopyWithImpl<NotifyChange_Replies>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is NotifyChange_Replies&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode {
    return Object.hash(runtimeType,field0);
}

@override
String toString() {
    return 'NotifyChange.replies(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $NotifyChange_RepliesCopyWith<$Res> implements $NotifyChangeCopyWith<$Res> {
  factory $NotifyChange_RepliesCopyWith(NotifyChange_Replies value, $Res Function(NotifyChange_Replies) _then) = _$NotifyChange_RepliesCopyWithImpl;
@useResult
$Res call({
 bool field0
});




}
/// @nodoc
class _$NotifyChange_RepliesCopyWithImpl<$Res>
    implements $NotifyChange_RepliesCopyWith<$Res> {
  _$NotifyChange_RepliesCopyWithImpl(this._self, this._then);

  final NotifyChange_Replies _self;
  final $Res Function(NotifyChange_Replies) _then;

/// Create a copy of NotifyChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(NotifyChange_Replies(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class NotifyChange_IgnoreEveryone extends NotifyChange {
  const NotifyChange_IgnoreEveryone(this.field0): super._();
  

@override final  bool field0;

/// Create a copy of NotifyChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$NotifyChange_IgnoreEveryoneCopyWith<NotifyChange_IgnoreEveryone> get copyWith => _$NotifyChange_IgnoreEveryoneCopyWithImpl<NotifyChange_IgnoreEveryone>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is NotifyChange_IgnoreEveryone&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode {
    return Object.hash(runtimeType,field0);
}

@override
String toString() {
    return 'NotifyChange.ignoreEveryone(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $NotifyChange_IgnoreEveryoneCopyWith<$Res> implements $NotifyChangeCopyWith<$Res> {
  factory $NotifyChange_IgnoreEveryoneCopyWith(NotifyChange_IgnoreEveryone value, $Res Function(NotifyChange_IgnoreEveryone) _then) = _$NotifyChange_IgnoreEveryoneCopyWithImpl;
@useResult
$Res call({
 bool field0
});




}
/// @nodoc
class _$NotifyChange_IgnoreEveryoneCopyWithImpl<$Res>
    implements $NotifyChange_IgnoreEveryoneCopyWith<$Res> {
  _$NotifyChange_IgnoreEveryoneCopyWithImpl(this._self, this._then);

  final NotifyChange_IgnoreEveryone _self;
  final $Res Function(NotifyChange_IgnoreEveryone) _then;

/// Create a copy of NotifyChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(NotifyChange_IgnoreEveryone(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class NotifyChange_FollowThreads extends NotifyChange {
  const NotifyChange_FollowThreads(this.field0): super._();
  

@override final  bool field0;

/// Create a copy of NotifyChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$NotifyChange_FollowThreadsCopyWith<NotifyChange_FollowThreads> get copyWith => _$NotifyChange_FollowThreadsCopyWithImpl<NotifyChange_FollowThreads>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is NotifyChange_FollowThreads&&(identical(other.field0, field0) || other.field0 == field0));
}


@override
int get hashCode {
    return Object.hash(runtimeType,field0);
}

@override
String toString() {
    return 'NotifyChange.followThreads(field0: $field0)';
}


}

/// @nodoc
abstract mixin class $NotifyChange_FollowThreadsCopyWith<$Res> implements $NotifyChangeCopyWith<$Res> {
  factory $NotifyChange_FollowThreadsCopyWith(NotifyChange_FollowThreads value, $Res Function(NotifyChange_FollowThreads) _then) = _$NotifyChange_FollowThreadsCopyWithImpl;
@useResult
$Res call({
 bool field0
});




}
/// @nodoc
class _$NotifyChange_FollowThreadsCopyWithImpl<$Res>
    implements $NotifyChange_FollowThreadsCopyWith<$Res> {
  _$NotifyChange_FollowThreadsCopyWithImpl(this._self, this._then);

  final NotifyChange_FollowThreads _self;
  final $Res Function(NotifyChange_FollowThreads) _then;

/// Create a copy of NotifyChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? field0 = null,}) {
  return _then(NotifyChange_FollowThreads(
null == field0 ? _self.field0 : field0 // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc
mixin _$Preview {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is Preview);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'Preview()';
}


}

/// @nodoc
class $PreviewCopyWith<$Res>  {
$PreviewCopyWith(Preview _, $Res Function(Preview) __);
}


/// Adds pattern-matching-related methods to [Preview].
extension PreviewPatterns on Preview {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( Preview_Page value)?  page,TResult Function( Preview_Picture value)?  picture,TResult Function( Preview_Quote value)?  quote,required TResult orElse(),}){
final _that = this;
switch (_that) {
case Preview_Page() when page != null:
return page(_that);case Preview_Picture() when picture != null:
return picture(_that);case Preview_Quote() when quote != null:
return quote(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( Preview_Page value)  page,required TResult Function( Preview_Picture value)  picture,required TResult Function( Preview_Quote value)  quote,}){
final _that = this;
switch (_that) {
case Preview_Page():
return page(_that);case Preview_Picture():
return picture(_that);case Preview_Quote():
return quote(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( Preview_Page value)?  page,TResult? Function( Preview_Picture value)?  picture,TResult? Function( Preview_Quote value)?  quote,}){
final _that = this;
switch (_that) {
case Preview_Page() when page != null:
return page(_that);case Preview_Picture() when picture != null:
return picture(_that);case Preview_Quote() when quote != null:
return quote(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( String url,  Disguise? disguise,  String site,  String title,  String text,  ImageTile? image)?  page,TResult Function( ImageTile image)?  picture,TResult Function( String url,  String author,  bool bot,  String channel,  PlatformInt64 at,  List<Span> spans,  int files)?  quote,required TResult orElse(),}) {final _that = this;
switch (_that) {
case Preview_Page() when page != null:
return page(_that.url,_that.disguise,_that.site,_that.title,_that.text,_that.image);case Preview_Picture() when picture != null:
return picture(_that.image);case Preview_Quote() when quote != null:
return quote(_that.url,_that.author,_that.bot,_that.channel,_that.at,_that.spans,_that.files);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( String url,  Disguise? disguise,  String site,  String title,  String text,  ImageTile? image)  page,required TResult Function( ImageTile image)  picture,required TResult Function( String url,  String author,  bool bot,  String channel,  PlatformInt64 at,  List<Span> spans,  int files)  quote,}) {final _that = this;
switch (_that) {
case Preview_Page():
return page(_that.url,_that.disguise,_that.site,_that.title,_that.text,_that.image);case Preview_Picture():
return picture(_that.image);case Preview_Quote():
return quote(_that.url,_that.author,_that.bot,_that.channel,_that.at,_that.spans,_that.files);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( String url,  Disguise? disguise,  String site,  String title,  String text,  ImageTile? image)?  page,TResult? Function( ImageTile image)?  picture,TResult? Function( String url,  String author,  bool bot,  String channel,  PlatformInt64 at,  List<Span> spans,  int files)?  quote,}) {final _that = this;
switch (_that) {
case Preview_Page() when page != null:
return page(_that.url,_that.disguise,_that.site,_that.title,_that.text,_that.image);case Preview_Picture() when picture != null:
return picture(_that.image);case Preview_Quote() when quote != null:
return quote(_that.url,_that.author,_that.bot,_that.channel,_that.at,_that.spans,_that.files);case _:
  return null;

}
}

}

/// @nodoc


class Preview_Page extends Preview {
  const Preview_Page({required this.url, this.disguise, required this.site, required this.title, required this.text, this.image}): super._();
  

/// Its address.
 final  String url;
/// It calls itself another site than that.
 final  Disguise? disguise;
/// The site's name, or empty.
 final  String site;
/// Its title, or the address of a page without one.
 final  String title;
/// What it says about itself, or empty.
 final  String text;
/// Its picture.
 final  ImageTile? image;

/// Create a copy of Preview
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$Preview_PageCopyWith<Preview_Page> get copyWith => _$Preview_PageCopyWithImpl<Preview_Page>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is Preview_Page&&(identical(other.url, url) || other.url == url)&&(identical(other.disguise, disguise) || other.disguise == disguise)&&(identical(other.site, site) || other.site == site)&&(identical(other.title, title) || other.title == title)&&(identical(other.text, text) || other.text == text)&&(identical(other.image, image) || other.image == image));
}


@override
int get hashCode {
    return Object.hash(runtimeType,url,disguise,site,title,text,image);
}

@override
String toString() {
    return 'Preview.page(url: $url, disguise: $disguise, site: $site, title: $title, text: $text, image: $image)';
}


}

/// @nodoc
abstract mixin class $Preview_PageCopyWith<$Res> implements $PreviewCopyWith<$Res> {
  factory $Preview_PageCopyWith(Preview_Page value, $Res Function(Preview_Page) _then) = _$Preview_PageCopyWithImpl;
@useResult
$Res call({
 String url, Disguise? disguise, String site, String title, String text, ImageTile? image
});




}
/// @nodoc
class _$Preview_PageCopyWithImpl<$Res>
    implements $Preview_PageCopyWith<$Res> {
  _$Preview_PageCopyWithImpl(this._self, this._then);

  final Preview_Page _self;
  final $Res Function(Preview_Page) _then;

/// Create a copy of Preview
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? url = null,Object? disguise = freezed,Object? site = null,Object? title = null,Object? text = null,Object? image = freezed,}) {
  return _then(Preview_Page(
url: null == url ? _self.url : url // ignore: cast_nullable_to_non_nullable
as String,disguise: freezed == disguise ? _self.disguise : disguise // ignore: cast_nullable_to_non_nullable
as Disguise?,site: null == site ? _self.site : site // ignore: cast_nullable_to_non_nullable
as String,title: null == title ? _self.title : title // ignore: cast_nullable_to_non_nullable
as String,text: null == text ? _self.text : text // ignore: cast_nullable_to_non_nullable
as String,image: freezed == image ? _self.image : image // ignore: cast_nullable_to_non_nullable
as ImageTile?,
  ));
}


}

/// @nodoc


class Preview_Picture extends Preview {
  const Preview_Picture({required this.image}): super._();
  

/// The picture.
 final  ImageTile image;

/// Create a copy of Preview
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$Preview_PictureCopyWith<Preview_Picture> get copyWith => _$Preview_PictureCopyWithImpl<Preview_Picture>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is Preview_Picture&&(identical(other.image, image) || other.image == image));
}


@override
int get hashCode {
    return Object.hash(runtimeType,image);
}

@override
String toString() {
    return 'Preview.picture(image: $image)';
}


}

/// @nodoc
abstract mixin class $Preview_PictureCopyWith<$Res> implements $PreviewCopyWith<$Res> {
  factory $Preview_PictureCopyWith(Preview_Picture value, $Res Function(Preview_Picture) _then) = _$Preview_PictureCopyWithImpl;
@useResult
$Res call({
 ImageTile image
});




}
/// @nodoc
class _$Preview_PictureCopyWithImpl<$Res>
    implements $Preview_PictureCopyWith<$Res> {
  _$Preview_PictureCopyWithImpl(this._self, this._then);

  final Preview_Picture _self;
  final $Res Function(Preview_Picture) _then;

/// Create a copy of Preview
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? image = null,}) {
  return _then(Preview_Picture(
image: null == image ? _self.image : image // ignore: cast_nullable_to_non_nullable
as ImageTile,
  ));
}


}

/// @nodoc


class Preview_Quote extends Preview {
  const Preview_Quote({required this.url, required this.author, required this.bot, required this.channel, required this.at, required  List<Span> spans, required this.files}): _spans = spans,super._();
  

/// Its link.
 final  String url;
/// Who wrote it. Empty until the phone knows their name.
 final  String author;
/// A bot or an integration wrote it.
 final  bool bot;
/// Its channel, or empty for a direct or group message.
 final  String channel;
/// When it was written, in milliseconds since 1970.
 final  PlatformInt64 at;
/// Its text, on one line.
 final  List<Span> _spans;
/// Its text, on one line.
 List<Span> get spans {
  if (_spans is EqualUnmodifiableListView) return _spans;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_spans);
}

/// How many files are with it.
 final  int files;

/// Create a copy of Preview
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$Preview_QuoteCopyWith<Preview_Quote> get copyWith => _$Preview_QuoteCopyWithImpl<Preview_Quote>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is Preview_Quote&&(identical(other.url, url) || other.url == url)&&(identical(other.author, author) || other.author == author)&&(identical(other.bot, bot) || other.bot == bot)&&(identical(other.channel, channel) || other.channel == channel)&&(identical(other.at, at) || other.at == at)&&const DeepCollectionEquality().equals(other.spans, _spans)&&(identical(other.files, files) || other.files == files));
}


@override
int get hashCode {
    return Object.hash(runtimeType,url,author,bot,channel,at,const DeepCollectionEquality().hash(_spans),files);
}

@override
String toString() {
    return 'Preview.quote(url: $url, author: $author, bot: $bot, channel: $channel, at: $at, spans: $spans, files: $files)';
}


}

/// @nodoc
abstract mixin class $Preview_QuoteCopyWith<$Res> implements $PreviewCopyWith<$Res> {
  factory $Preview_QuoteCopyWith(Preview_Quote value, $Res Function(Preview_Quote) _then) = _$Preview_QuoteCopyWithImpl;
@useResult
$Res call({
 String url, String author, bool bot, String channel, PlatformInt64 at, List<Span> spans, int files
});




}
/// @nodoc
class _$Preview_QuoteCopyWithImpl<$Res>
    implements $Preview_QuoteCopyWith<$Res> {
  _$Preview_QuoteCopyWithImpl(this._self, this._then);

  final Preview_Quote _self;
  final $Res Function(Preview_Quote) _then;

/// Create a copy of Preview
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? url = null,Object? author = null,Object? bot = null,Object? channel = null,Object? at = null,Object? spans = null,Object? files = null,}) {
  return _then(Preview_Quote(
url: null == url ? _self.url : url // ignore: cast_nullable_to_non_nullable
as String,author: null == author ? _self.author : author // ignore: cast_nullable_to_non_nullable
as String,bot: null == bot ? _self.bot : bot // ignore: cast_nullable_to_non_nullable
as bool,channel: null == channel ? _self.channel : channel // ignore: cast_nullable_to_non_nullable
as String,at: null == at ? _self.at : at // ignore: cast_nullable_to_non_nullable
as PlatformInt64,spans: null == spans ? _self._spans : spans // ignore: cast_nullable_to_non_nullable
as List<Span>,files: null == files ? _self.files : files // ignore: cast_nullable_to_non_nullable
as int,
  ));
}


}

/// @nodoc
mixin _$RichBlock {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is RichBlock);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'RichBlock()';
}


}

/// @nodoc
class $RichBlockCopyWith<$Res>  {
$RichBlockCopyWith(RichBlock _, $Res Function(RichBlock) __);
}


/// Adds pattern-matching-related methods to [RichBlock].
extension RichBlockPatterns on RichBlock {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( RichBlock_Paragraph value)?  paragraph,TResult Function( RichBlock_Heading value)?  heading,TResult Function( RichBlock_Code value)?  code,TResult Function( RichBlock_Quote value)?  quote,TResult Function( RichBlock_ListItem value)?  listItem,TResult Function( RichBlock_Table value)?  table,TResult Function( RichBlock_Pictures value)?  pictures,TResult Function( RichBlock_Rule value)?  rule,required TResult orElse(),}){
final _that = this;
switch (_that) {
case RichBlock_Paragraph() when paragraph != null:
return paragraph(_that);case RichBlock_Heading() when heading != null:
return heading(_that);case RichBlock_Code() when code != null:
return code(_that);case RichBlock_Quote() when quote != null:
return quote(_that);case RichBlock_ListItem() when listItem != null:
return listItem(_that);case RichBlock_Table() when table != null:
return table(_that);case RichBlock_Pictures() when pictures != null:
return pictures(_that);case RichBlock_Rule() when rule != null:
return rule(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( RichBlock_Paragraph value)  paragraph,required TResult Function( RichBlock_Heading value)  heading,required TResult Function( RichBlock_Code value)  code,required TResult Function( RichBlock_Quote value)  quote,required TResult Function( RichBlock_ListItem value)  listItem,required TResult Function( RichBlock_Table value)  table,required TResult Function( RichBlock_Pictures value)  pictures,required TResult Function( RichBlock_Rule value)  rule,}){
final _that = this;
switch (_that) {
case RichBlock_Paragraph():
return paragraph(_that);case RichBlock_Heading():
return heading(_that);case RichBlock_Code():
return code(_that);case RichBlock_Quote():
return quote(_that);case RichBlock_ListItem():
return listItem(_that);case RichBlock_Table():
return table(_that);case RichBlock_Pictures():
return pictures(_that);case RichBlock_Rule():
return rule(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( RichBlock_Paragraph value)?  paragraph,TResult? Function( RichBlock_Heading value)?  heading,TResult? Function( RichBlock_Code value)?  code,TResult? Function( RichBlock_Quote value)?  quote,TResult? Function( RichBlock_ListItem value)?  listItem,TResult? Function( RichBlock_Table value)?  table,TResult? Function( RichBlock_Pictures value)?  pictures,TResult? Function( RichBlock_Rule value)?  rule,}){
final _that = this;
switch (_that) {
case RichBlock_Paragraph() when paragraph != null:
return paragraph(_that);case RichBlock_Heading() when heading != null:
return heading(_that);case RichBlock_Code() when code != null:
return code(_that);case RichBlock_Quote() when quote != null:
return quote(_that);case RichBlock_ListItem() when listItem != null:
return listItem(_that);case RichBlock_Table() when table != null:
return table(_that);case RichBlock_Pictures() when pictures != null:
return pictures(_that);case RichBlock_Rule() when rule != null:
return rule(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( List<Span> spans)?  paragraph,TResult Function( int level,  List<Span> spans)?  heading,TResult Function( String language,  String code)?  code,TResult Function( List<RichBlock> blocks)?  quote,TResult Function( int depth,  String marker,  List<Span> spans)?  listItem,TResult Function( List<List<List<Span>>> rows,  List<ColumnSide> sides)?  table,TResult Function( List<WrittenPicture> pictures)?  pictures,TResult Function()?  rule,required TResult orElse(),}) {final _that = this;
switch (_that) {
case RichBlock_Paragraph() when paragraph != null:
return paragraph(_that.spans);case RichBlock_Heading() when heading != null:
return heading(_that.level,_that.spans);case RichBlock_Code() when code != null:
return code(_that.language,_that.code);case RichBlock_Quote() when quote != null:
return quote(_that.blocks);case RichBlock_ListItem() when listItem != null:
return listItem(_that.depth,_that.marker,_that.spans);case RichBlock_Table() when table != null:
return table(_that.rows,_that.sides);case RichBlock_Pictures() when pictures != null:
return pictures(_that.pictures);case RichBlock_Rule() when rule != null:
return rule();case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( List<Span> spans)  paragraph,required TResult Function( int level,  List<Span> spans)  heading,required TResult Function( String language,  String code)  code,required TResult Function( List<RichBlock> blocks)  quote,required TResult Function( int depth,  String marker,  List<Span> spans)  listItem,required TResult Function( List<List<List<Span>>> rows,  List<ColumnSide> sides)  table,required TResult Function( List<WrittenPicture> pictures)  pictures,required TResult Function()  rule,}) {final _that = this;
switch (_that) {
case RichBlock_Paragraph():
return paragraph(_that.spans);case RichBlock_Heading():
return heading(_that.level,_that.spans);case RichBlock_Code():
return code(_that.language,_that.code);case RichBlock_Quote():
return quote(_that.blocks);case RichBlock_ListItem():
return listItem(_that.depth,_that.marker,_that.spans);case RichBlock_Table():
return table(_that.rows,_that.sides);case RichBlock_Pictures():
return pictures(_that.pictures);case RichBlock_Rule():
return rule();}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( List<Span> spans)?  paragraph,TResult? Function( int level,  List<Span> spans)?  heading,TResult? Function( String language,  String code)?  code,TResult? Function( List<RichBlock> blocks)?  quote,TResult? Function( int depth,  String marker,  List<Span> spans)?  listItem,TResult? Function( List<List<List<Span>>> rows,  List<ColumnSide> sides)?  table,TResult? Function( List<WrittenPicture> pictures)?  pictures,TResult? Function()?  rule,}) {final _that = this;
switch (_that) {
case RichBlock_Paragraph() when paragraph != null:
return paragraph(_that.spans);case RichBlock_Heading() when heading != null:
return heading(_that.level,_that.spans);case RichBlock_Code() when code != null:
return code(_that.language,_that.code);case RichBlock_Quote() when quote != null:
return quote(_that.blocks);case RichBlock_ListItem() when listItem != null:
return listItem(_that.depth,_that.marker,_that.spans);case RichBlock_Table() when table != null:
return table(_that.rows,_that.sides);case RichBlock_Pictures() when pictures != null:
return pictures(_that.pictures);case RichBlock_Rule() when rule != null:
return rule();case _:
  return null;

}
}

}

/// @nodoc


class RichBlock_Paragraph extends RichBlock {
  const RichBlock_Paragraph({required  List<Span> spans}): _spans = spans,super._();
  

/// The text.
 final  List<Span> _spans;
/// The text.
 List<Span> get spans {
  if (_spans is EqualUnmodifiableListView) return _spans;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_spans);
}


/// Create a copy of RichBlock
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$RichBlock_ParagraphCopyWith<RichBlock_Paragraph> get copyWith => _$RichBlock_ParagraphCopyWithImpl<RichBlock_Paragraph>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is RichBlock_Paragraph&&const DeepCollectionEquality().equals(other.spans, _spans));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_spans));
}

@override
String toString() {
    return 'RichBlock.paragraph(spans: $spans)';
}


}

/// @nodoc
abstract mixin class $RichBlock_ParagraphCopyWith<$Res> implements $RichBlockCopyWith<$Res> {
  factory $RichBlock_ParagraphCopyWith(RichBlock_Paragraph value, $Res Function(RichBlock_Paragraph) _then) = _$RichBlock_ParagraphCopyWithImpl;
@useResult
$Res call({
 List<Span> spans
});




}
/// @nodoc
class _$RichBlock_ParagraphCopyWithImpl<$Res>
    implements $RichBlock_ParagraphCopyWith<$Res> {
  _$RichBlock_ParagraphCopyWithImpl(this._self, this._then);

  final RichBlock_Paragraph _self;
  final $Res Function(RichBlock_Paragraph) _then;

/// Create a copy of RichBlock
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? spans = null,}) {
  return _then(RichBlock_Paragraph(
spans: null == spans ? _self._spans : spans // ignore: cast_nullable_to_non_nullable
as List<Span>,
  ));
}


}

/// @nodoc


class RichBlock_Heading extends RichBlock {
  const RichBlock_Heading({required this.level, required  List<Span> spans}): _spans = spans,super._();
  

/// 1 (largest) to 6.
 final  int level;
/// The text.
 final  List<Span> _spans;
/// The text.
 List<Span> get spans {
  if (_spans is EqualUnmodifiableListView) return _spans;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_spans);
}


/// Create a copy of RichBlock
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$RichBlock_HeadingCopyWith<RichBlock_Heading> get copyWith => _$RichBlock_HeadingCopyWithImpl<RichBlock_Heading>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is RichBlock_Heading&&(identical(other.level, level) || other.level == level)&&const DeepCollectionEquality().equals(other.spans, _spans));
}


@override
int get hashCode {
    return Object.hash(runtimeType,level,const DeepCollectionEquality().hash(_spans));
}

@override
String toString() {
    return 'RichBlock.heading(level: $level, spans: $spans)';
}


}

/// @nodoc
abstract mixin class $RichBlock_HeadingCopyWith<$Res> implements $RichBlockCopyWith<$Res> {
  factory $RichBlock_HeadingCopyWith(RichBlock_Heading value, $Res Function(RichBlock_Heading) _then) = _$RichBlock_HeadingCopyWithImpl;
@useResult
$Res call({
 int level, List<Span> spans
});




}
/// @nodoc
class _$RichBlock_HeadingCopyWithImpl<$Res>
    implements $RichBlock_HeadingCopyWith<$Res> {
  _$RichBlock_HeadingCopyWithImpl(this._self, this._then);

  final RichBlock_Heading _self;
  final $Res Function(RichBlock_Heading) _then;

/// Create a copy of RichBlock
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? level = null,Object? spans = null,}) {
  return _then(RichBlock_Heading(
level: null == level ? _self.level : level // ignore: cast_nullable_to_non_nullable
as int,spans: null == spans ? _self._spans : spans // ignore: cast_nullable_to_non_nullable
as List<Span>,
  ));
}


}

/// @nodoc


class RichBlock_Code extends RichBlock {
  const RichBlock_Code({required this.language, required this.code}): super._();
  

/// As written after the three backticks, or empty.
 final  String language;
/// The code.
 final  String code;

/// Create a copy of RichBlock
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$RichBlock_CodeCopyWith<RichBlock_Code> get copyWith => _$RichBlock_CodeCopyWithImpl<RichBlock_Code>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is RichBlock_Code&&(identical(other.language, language) || other.language == language)&&(identical(other.code, code) || other.code == code));
}


@override
int get hashCode {
    return Object.hash(runtimeType,language,code);
}

@override
String toString() {
    return 'RichBlock.code(language: $language, code: $code)';
}


}

/// @nodoc
abstract mixin class $RichBlock_CodeCopyWith<$Res> implements $RichBlockCopyWith<$Res> {
  factory $RichBlock_CodeCopyWith(RichBlock_Code value, $Res Function(RichBlock_Code) _then) = _$RichBlock_CodeCopyWithImpl;
@useResult
$Res call({
 String language, String code
});




}
/// @nodoc
class _$RichBlock_CodeCopyWithImpl<$Res>
    implements $RichBlock_CodeCopyWith<$Res> {
  _$RichBlock_CodeCopyWithImpl(this._self, this._then);

  final RichBlock_Code _self;
  final $Res Function(RichBlock_Code) _then;

/// Create a copy of RichBlock
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? language = null,Object? code = null,}) {
  return _then(RichBlock_Code(
language: null == language ? _self.language : language // ignore: cast_nullable_to_non_nullable
as String,code: null == code ? _self.code : code // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class RichBlock_Quote extends RichBlock {
  const RichBlock_Quote({required  List<RichBlock> blocks}): _blocks = blocks,super._();
  

/// What is quoted.
 final  List<RichBlock> _blocks;
/// What is quoted.
 List<RichBlock> get blocks {
  if (_blocks is EqualUnmodifiableListView) return _blocks;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_blocks);
}


/// Create a copy of RichBlock
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$RichBlock_QuoteCopyWith<RichBlock_Quote> get copyWith => _$RichBlock_QuoteCopyWithImpl<RichBlock_Quote>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is RichBlock_Quote&&const DeepCollectionEquality().equals(other.blocks, _blocks));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_blocks));
}

@override
String toString() {
    return 'RichBlock.quote(blocks: $blocks)';
}


}

/// @nodoc
abstract mixin class $RichBlock_QuoteCopyWith<$Res> implements $RichBlockCopyWith<$Res> {
  factory $RichBlock_QuoteCopyWith(RichBlock_Quote value, $Res Function(RichBlock_Quote) _then) = _$RichBlock_QuoteCopyWithImpl;
@useResult
$Res call({
 List<RichBlock> blocks
});




}
/// @nodoc
class _$RichBlock_QuoteCopyWithImpl<$Res>
    implements $RichBlock_QuoteCopyWith<$Res> {
  _$RichBlock_QuoteCopyWithImpl(this._self, this._then);

  final RichBlock_Quote _self;
  final $Res Function(RichBlock_Quote) _then;

/// Create a copy of RichBlock
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? blocks = null,}) {
  return _then(RichBlock_Quote(
blocks: null == blocks ? _self._blocks : blocks // ignore: cast_nullable_to_non_nullable
as List<RichBlock>,
  ));
}


}

/// @nodoc


class RichBlock_ListItem extends RichBlock {
  const RichBlock_ListItem({required this.depth, required this.marker, required  List<Span> spans}): _spans = spans,super._();
  

/// 0 for the outer list.
 final  int depth;
/// `•`, `1.`, `☐` or `☑`.
 final  String marker;
/// The text.
 final  List<Span> _spans;
/// The text.
 List<Span> get spans {
  if (_spans is EqualUnmodifiableListView) return _spans;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_spans);
}


/// Create a copy of RichBlock
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$RichBlock_ListItemCopyWith<RichBlock_ListItem> get copyWith => _$RichBlock_ListItemCopyWithImpl<RichBlock_ListItem>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is RichBlock_ListItem&&(identical(other.depth, depth) || other.depth == depth)&&(identical(other.marker, marker) || other.marker == marker)&&const DeepCollectionEquality().equals(other.spans, _spans));
}


@override
int get hashCode {
    return Object.hash(runtimeType,depth,marker,const DeepCollectionEquality().hash(_spans));
}

@override
String toString() {
    return 'RichBlock.listItem(depth: $depth, marker: $marker, spans: $spans)';
}


}

/// @nodoc
abstract mixin class $RichBlock_ListItemCopyWith<$Res> implements $RichBlockCopyWith<$Res> {
  factory $RichBlock_ListItemCopyWith(RichBlock_ListItem value, $Res Function(RichBlock_ListItem) _then) = _$RichBlock_ListItemCopyWithImpl;
@useResult
$Res call({
 int depth, String marker, List<Span> spans
});




}
/// @nodoc
class _$RichBlock_ListItemCopyWithImpl<$Res>
    implements $RichBlock_ListItemCopyWith<$Res> {
  _$RichBlock_ListItemCopyWithImpl(this._self, this._then);

  final RichBlock_ListItem _self;
  final $Res Function(RichBlock_ListItem) _then;

/// Create a copy of RichBlock
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? depth = null,Object? marker = null,Object? spans = null,}) {
  return _then(RichBlock_ListItem(
depth: null == depth ? _self.depth : depth // ignore: cast_nullable_to_non_nullable
as int,marker: null == marker ? _self.marker : marker // ignore: cast_nullable_to_non_nullable
as String,spans: null == spans ? _self._spans : spans // ignore: cast_nullable_to_non_nullable
as List<Span>,
  ));
}


}

/// @nodoc


class RichBlock_Table extends RichBlock {
  const RichBlock_Table({required  List<List<List<Span>>> rows, required  List<ColumnSide> sides}): _rows = rows,_sides = sides,super._();
  

/// Rows of cells; the first row is the header.
 final  List<List<List<Span>>> _rows;
/// Rows of cells; the first row is the header.
 List<List<List<Span>>> get rows {
  if (_rows is EqualUnmodifiableListView) return _rows;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_rows);
}

/// Which side each column keeps to.
 final  List<ColumnSide> _sides;
/// Which side each column keeps to.
 List<ColumnSide> get sides {
  if (_sides is EqualUnmodifiableListView) return _sides;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_sides);
}


/// Create a copy of RichBlock
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$RichBlock_TableCopyWith<RichBlock_Table> get copyWith => _$RichBlock_TableCopyWithImpl<RichBlock_Table>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is RichBlock_Table&&const DeepCollectionEquality().equals(other.rows, _rows)&&const DeepCollectionEquality().equals(other.sides, _sides));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_rows),const DeepCollectionEquality().hash(_sides));
}

@override
String toString() {
    return 'RichBlock.table(rows: $rows, sides: $sides)';
}


}

/// @nodoc
abstract mixin class $RichBlock_TableCopyWith<$Res> implements $RichBlockCopyWith<$Res> {
  factory $RichBlock_TableCopyWith(RichBlock_Table value, $Res Function(RichBlock_Table) _then) = _$RichBlock_TableCopyWithImpl;
@useResult
$Res call({
 List<List<List<Span>>> rows, List<ColumnSide> sides
});




}
/// @nodoc
class _$RichBlock_TableCopyWithImpl<$Res>
    implements $RichBlock_TableCopyWith<$Res> {
  _$RichBlock_TableCopyWithImpl(this._self, this._then);

  final RichBlock_Table _self;
  final $Res Function(RichBlock_Table) _then;

/// Create a copy of RichBlock
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? rows = null,Object? sides = null,}) {
  return _then(RichBlock_Table(
rows: null == rows ? _self._rows : rows // ignore: cast_nullable_to_non_nullable
as List<List<List<Span>>>,sides: null == sides ? _self._sides : sides // ignore: cast_nullable_to_non_nullable
as List<ColumnSide>,
  ));
}


}

/// @nodoc


class RichBlock_Pictures extends RichBlock {
  const RichBlock_Pictures({required  List<WrittenPicture> pictures}): _pictures = pictures,super._();
  

/// Each of them.
 final  List<WrittenPicture> _pictures;
/// Each of them.
 List<WrittenPicture> get pictures {
  if (_pictures is EqualUnmodifiableListView) return _pictures;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_pictures);
}


/// Create a copy of RichBlock
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$RichBlock_PicturesCopyWith<RichBlock_Pictures> get copyWith => _$RichBlock_PicturesCopyWithImpl<RichBlock_Pictures>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is RichBlock_Pictures&&const DeepCollectionEquality().equals(other.pictures, _pictures));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_pictures));
}

@override
String toString() {
    return 'RichBlock.pictures(pictures: $pictures)';
}


}

/// @nodoc
abstract mixin class $RichBlock_PicturesCopyWith<$Res> implements $RichBlockCopyWith<$Res> {
  factory $RichBlock_PicturesCopyWith(RichBlock_Pictures value, $Res Function(RichBlock_Pictures) _then) = _$RichBlock_PicturesCopyWithImpl;
@useResult
$Res call({
 List<WrittenPicture> pictures
});




}
/// @nodoc
class _$RichBlock_PicturesCopyWithImpl<$Res>
    implements $RichBlock_PicturesCopyWith<$Res> {
  _$RichBlock_PicturesCopyWithImpl(this._self, this._then);

  final RichBlock_Pictures _self;
  final $Res Function(RichBlock_Pictures) _then;

/// Create a copy of RichBlock
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? pictures = null,}) {
  return _then(RichBlock_Pictures(
pictures: null == pictures ? _self._pictures : pictures // ignore: cast_nullable_to_non_nullable
as List<WrittenPicture>,
  ));
}


}

/// @nodoc


class RichBlock_Rule extends RichBlock {
  const RichBlock_Rule(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is RichBlock_Rule);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'RichBlock.rule()';
}


}




/// @nodoc
mixin _$Transfer {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is Transfer);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'Transfer()';
}


}

/// @nodoc
class $TransferCopyWith<$Res>  {
$TransferCopyWith(Transfer _, $Res Function(Transfer) __);
}


/// Adds pattern-matching-related methods to [Transfer].
extension TransferPatterns on Transfer {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( Transfer_Moving value)?  moving,TResult Function( Transfer_Done value)?  done,TResult Function( Transfer_Failed value)?  failed,required TResult orElse(),}){
final _that = this;
switch (_that) {
case Transfer_Moving() when moving != null:
return moving(_that);case Transfer_Done() when done != null:
return done(_that);case Transfer_Failed() when failed != null:
return failed(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( Transfer_Moving value)  moving,required TResult Function( Transfer_Done value)  done,required TResult Function( Transfer_Failed value)  failed,}){
final _that = this;
switch (_that) {
case Transfer_Moving():
return moving(_that);case Transfer_Done():
return done(_that);case Transfer_Failed():
return failed(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( Transfer_Moving value)?  moving,TResult? Function( Transfer_Done value)?  done,TResult? Function( Transfer_Failed value)?  failed,}){
final _that = this;
switch (_that) {
case Transfer_Moving() when moving != null:
return moving(_that);case Transfer_Done() when done != null:
return done(_that);case Transfer_Failed() when failed != null:
return failed(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( double progress)?  moving,TResult Function( String result)?  done,TResult Function( String reason)?  failed,required TResult orElse(),}) {final _that = this;
switch (_that) {
case Transfer_Moving() when moving != null:
return moving(_that.progress);case Transfer_Done() when done != null:
return done(_that.result);case Transfer_Failed() when failed != null:
return failed(_that.reason);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( double progress)  moving,required TResult Function( String result)  done,required TResult Function( String reason)  failed,}) {final _that = this;
switch (_that) {
case Transfer_Moving():
return moving(_that.progress);case Transfer_Done():
return done(_that.result);case Transfer_Failed():
return failed(_that.reason);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( double progress)?  moving,TResult? Function( String result)?  done,TResult? Function( String reason)?  failed,}) {final _that = this;
switch (_that) {
case Transfer_Moving() when moving != null:
return moving(_that.progress);case Transfer_Done() when done != null:
return done(_that.result);case Transfer_Failed() when failed != null:
return failed(_that.reason);case _:
  return null;

}
}

}

/// @nodoc


class Transfer_Moving extends Transfer {
  const Transfer_Moving({required this.progress}): super._();
  

/// How much of it is there.
 final  double progress;

/// Create a copy of Transfer
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$Transfer_MovingCopyWith<Transfer_Moving> get copyWith => _$Transfer_MovingCopyWithImpl<Transfer_Moving>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is Transfer_Moving&&(identical(other.progress, progress) || other.progress == progress));
}


@override
int get hashCode {
    return Object.hash(runtimeType,progress);
}

@override
String toString() {
    return 'Transfer.moving(progress: $progress)';
}


}

/// @nodoc
abstract mixin class $Transfer_MovingCopyWith<$Res> implements $TransferCopyWith<$Res> {
  factory $Transfer_MovingCopyWith(Transfer_Moving value, $Res Function(Transfer_Moving) _then) = _$Transfer_MovingCopyWithImpl;
@useResult
$Res call({
 double progress
});




}
/// @nodoc
class _$Transfer_MovingCopyWithImpl<$Res>
    implements $Transfer_MovingCopyWith<$Res> {
  _$Transfer_MovingCopyWithImpl(this._self, this._then);

  final Transfer_Moving _self;
  final $Res Function(Transfer_Moving) _then;

/// Create a copy of Transfer
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? progress = null,}) {
  return _then(Transfer_Moving(
progress: null == progress ? _self.progress : progress // ignore: cast_nullable_to_non_nullable
as double,
  ));
}


}

/// @nodoc


class Transfer_Done extends Transfer {
  const Transfer_Done({required this.result}): super._();
  

/// An upload's id on the server, for `send_message`, or where a
/// download is on the phone.
 final  String result;

/// Create a copy of Transfer
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$Transfer_DoneCopyWith<Transfer_Done> get copyWith => _$Transfer_DoneCopyWithImpl<Transfer_Done>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is Transfer_Done&&(identical(other.result, result) || other.result == result));
}


@override
int get hashCode {
    return Object.hash(runtimeType,result);
}

@override
String toString() {
    return 'Transfer.done(result: $result)';
}


}

/// @nodoc
abstract mixin class $Transfer_DoneCopyWith<$Res> implements $TransferCopyWith<$Res> {
  factory $Transfer_DoneCopyWith(Transfer_Done value, $Res Function(Transfer_Done) _then) = _$Transfer_DoneCopyWithImpl;
@useResult
$Res call({
 String result
});




}
/// @nodoc
class _$Transfer_DoneCopyWithImpl<$Res>
    implements $Transfer_DoneCopyWith<$Res> {
  _$Transfer_DoneCopyWithImpl(this._self, this._then);

  final Transfer_Done _self;
  final $Res Function(Transfer_Done) _then;

/// Create a copy of Transfer
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? result = null,}) {
  return _then(Transfer_Done(
result: null == result ? _self.result : result // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class Transfer_Failed extends Transfer {
  const Transfer_Failed({required this.reason}): super._();
  

/// Why, in a sentence.
 final  String reason;

/// Create a copy of Transfer
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$Transfer_FailedCopyWith<Transfer_Failed> get copyWith => _$Transfer_FailedCopyWithImpl<Transfer_Failed>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is Transfer_Failed&&(identical(other.reason, reason) || other.reason == reason));
}


@override
int get hashCode {
    return Object.hash(runtimeType,reason);
}

@override
String toString() {
    return 'Transfer.failed(reason: $reason)';
}


}

/// @nodoc
abstract mixin class $Transfer_FailedCopyWith<$Res> implements $TransferCopyWith<$Res> {
  factory $Transfer_FailedCopyWith(Transfer_Failed value, $Res Function(Transfer_Failed) _then) = _$Transfer_FailedCopyWithImpl;
@useResult
$Res call({
 String reason
});




}
/// @nodoc
class _$Transfer_FailedCopyWithImpl<$Res>
    implements $Transfer_FailedCopyWith<$Res> {
  _$Transfer_FailedCopyWithImpl(this._self, this._then);

  final Transfer_Failed _self;
  final $Res Function(Transfer_Failed) _then;

/// Create a copy of Transfer
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? reason = null,}) {
  return _then(Transfer_Failed(
reason: null == reason ? _self.reason : reason // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

// dart format on
