// GENERATED CODE - DO NOT MODIFY BY HAND
// coverage:ignore-file
// ignore_for_file: type=lint, type=warning, deprecated_member_use, deprecated_member_use_from_same_package
// ignore_for_file: unused_element, deprecated_member_use, deprecated_member_use_from_same_package, use_function_type_syntax_for_parameters, unnecessary_const, avoid_init_to_null, invalid_override_different_default_values_named, prefer_expression_function_bodies, annotate_overrides, invalid_annotation_target, unnecessary_question_mark

part of 'account.dart';

// **************************************************************************
// FreezedGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// dart format off
T _$identity<T>(T value) => value;
/// @nodoc
mixin _$Arrival {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is Arrival);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'Arrival()';
}


}

/// @nodoc
class $ArrivalCopyWith<$Res>  {
$ArrivalCopyWith(Arrival _, $Res Function(Arrival) __);
}


/// Adds pattern-matching-related methods to [Arrival].
extension ArrivalPatterns on Arrival {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( Arrival_Nothing value)?  nothing,TResult Function( Arrival_Elsewhere value)?  elsewhere,TResult Function( Arrival_Inside value)?  inside,required TResult orElse(),}){
final _that = this;
switch (_that) {
case Arrival_Nothing() when nothing != null:
return nothing(_that);case Arrival_Elsewhere() when elsewhere != null:
return elsewhere(_that);case Arrival_Inside() when inside != null:
return inside(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( Arrival_Nothing value)  nothing,required TResult Function( Arrival_Elsewhere value)  elsewhere,required TResult Function( Arrival_Inside value)  inside,}){
final _that = this;
switch (_that) {
case Arrival_Nothing():
return nothing(_that);case Arrival_Elsewhere():
return elsewhere(_that);case Arrival_Inside():
return inside(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( Arrival_Nothing value)?  nothing,TResult? Function( Arrival_Elsewhere value)?  elsewhere,TResult? Function( Arrival_Inside value)?  inside,}){
final _that = this;
switch (_that) {
case Arrival_Nothing() when nothing != null:
return nothing(_that);case Arrival_Elsewhere() when elsewhere != null:
return elsewhere(_that);case Arrival_Inside() when inside != null:
return inside(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  nothing,TResult Function( String address)?  elsewhere,TResult Function( int account,  String url)?  inside,required TResult orElse(),}) {final _that = this;
switch (_that) {
case Arrival_Nothing() when nothing != null:
return nothing();case Arrival_Elsewhere() when elsewhere != null:
return elsewhere(_that.address);case Arrival_Inside() when inside != null:
return inside(_that.account,_that.url);case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  nothing,required TResult Function( String address)  elsewhere,required TResult Function( int account,  String url)  inside,}) {final _that = this;
switch (_that) {
case Arrival_Nothing():
return nothing();case Arrival_Elsewhere():
return elsewhere(_that.address);case Arrival_Inside():
return inside(_that.account,_that.url);}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  nothing,TResult? Function( String address)?  elsewhere,TResult? Function( int account,  String url)?  inside,}) {final _that = this;
switch (_that) {
case Arrival_Nothing() when nothing != null:
return nothing();case Arrival_Elsewhere() when elsewhere != null:
return elsewhere(_that.address);case Arrival_Inside() when inside != null:
return inside(_that.account,_that.url);case _:
  return null;

}
}

}

/// @nodoc


class Arrival_Nothing extends Arrival {
  const Arrival_Nothing(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is Arrival_Nothing);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'Arrival.nothing()';
}


}




/// @nodoc


class Arrival_Elsewhere extends Arrival {
  const Arrival_Elsewhere({required this.address}): super._();
  

/// What to add it by, as `check_server` takes it.
 final  String address;

/// Create a copy of Arrival
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$Arrival_ElsewhereCopyWith<Arrival_Elsewhere> get copyWith => _$Arrival_ElsewhereCopyWithImpl<Arrival_Elsewhere>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is Arrival_Elsewhere&&(identical(other.address, address) || other.address == address));
}


@override
int get hashCode {
    return Object.hash(runtimeType,address);
}

@override
String toString() {
    return 'Arrival.elsewhere(address: $address)';
}


}

/// @nodoc
abstract mixin class $Arrival_ElsewhereCopyWith<$Res> implements $ArrivalCopyWith<$Res> {
  factory $Arrival_ElsewhereCopyWith(Arrival_Elsewhere value, $Res Function(Arrival_Elsewhere) _then) = _$Arrival_ElsewhereCopyWithImpl;
@useResult
$Res call({
 String address
});




}
/// @nodoc
class _$Arrival_ElsewhereCopyWithImpl<$Res>
    implements $Arrival_ElsewhereCopyWith<$Res> {
  _$Arrival_ElsewhereCopyWithImpl(this._self, this._then);

  final Arrival_Elsewhere _self;
  final $Res Function(Arrival_Elsewhere) _then;

/// Create a copy of Arrival
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? address = null,}) {
  return _then(Arrival_Elsewhere(
address: null == address ? _self.address : address // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class Arrival_Inside extends Arrival {
  const Arrival_Inside({required this.account, required this.url}): super._();
  

/// Which of the accounts it is on.
 final  int account;
/// The link to follow there.
 final  String url;

/// Create a copy of Arrival
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$Arrival_InsideCopyWith<Arrival_Inside> get copyWith => _$Arrival_InsideCopyWithImpl<Arrival_Inside>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is Arrival_Inside&&(identical(other.account, account) || other.account == account)&&(identical(other.url, url) || other.url == url));
}


@override
int get hashCode {
    return Object.hash(runtimeType,account,url);
}

@override
String toString() {
    return 'Arrival.inside(account: $account, url: $url)';
}


}

/// @nodoc
abstract mixin class $Arrival_InsideCopyWith<$Res> implements $ArrivalCopyWith<$Res> {
  factory $Arrival_InsideCopyWith(Arrival_Inside value, $Res Function(Arrival_Inside) _then) = _$Arrival_InsideCopyWithImpl;
@useResult
$Res call({
 int account, String url
});




}
/// @nodoc
class _$Arrival_InsideCopyWithImpl<$Res>
    implements $Arrival_InsideCopyWith<$Res> {
  _$Arrival_InsideCopyWithImpl(this._self, this._then);

  final Arrival_Inside _self;
  final $Res Function(Arrival_Inside) _then;

/// Create a copy of Arrival
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? account = null,Object? url = null,}) {
  return _then(Arrival_Inside(
account: null == account ? _self.account : account // ignore: cast_nullable_to_non_nullable
as int,url: null == url ? _self.url : url // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc
mixin _$ServerAnswer {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ServerAnswer);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ServerAnswer()';
}


}

/// @nodoc
class $ServerAnswerCopyWith<$Res>  {
$ServerAnswerCopyWith(ServerAnswer _, $Res Function(ServerAnswer) __);
}


/// Adds pattern-matching-related methods to [ServerAnswer].
extension ServerAnswerPatterns on ServerAnswer {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( ServerAnswer_Found value)?  found,TResult Function( ServerAnswer_NeedsSecret value)?  needsSecret,TResult Function( ServerAnswer_Failed value)?  failed,required TResult orElse(),}){
final _that = this;
switch (_that) {
case ServerAnswer_Found() when found != null:
return found(_that);case ServerAnswer_NeedsSecret() when needsSecret != null:
return needsSecret(_that);case ServerAnswer_Failed() when failed != null:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( ServerAnswer_Found value)  found,required TResult Function( ServerAnswer_NeedsSecret value)  needsSecret,required TResult Function( ServerAnswer_Failed value)  failed,}){
final _that = this;
switch (_that) {
case ServerAnswer_Found():
return found(_that);case ServerAnswer_NeedsSecret():
return needsSecret(_that);case ServerAnswer_Failed():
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( ServerAnswer_Found value)?  found,TResult? Function( ServerAnswer_NeedsSecret value)?  needsSecret,TResult? Function( ServerAnswer_Failed value)?  failed,}){
final _that = this;
switch (_that) {
case ServerAnswer_Found() when found != null:
return found(_that);case ServerAnswer_NeedsSecret() when needsSecret != null:
return needsSecret(_that);case ServerAnswer_Failed() when failed != null:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( ServerInfo server)?  found,TResult Function()?  needsSecret,TResult Function( String message)?  failed,required TResult orElse(),}) {final _that = this;
switch (_that) {
case ServerAnswer_Found() when found != null:
return found(_that.server);case ServerAnswer_NeedsSecret() when needsSecret != null:
return needsSecret();case ServerAnswer_Failed() when failed != null:
return failed(_that.message);case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( ServerInfo server)  found,required TResult Function()  needsSecret,required TResult Function( String message)  failed,}) {final _that = this;
switch (_that) {
case ServerAnswer_Found():
return found(_that.server);case ServerAnswer_NeedsSecret():
return needsSecret();case ServerAnswer_Failed():
return failed(_that.message);}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( ServerInfo server)?  found,TResult? Function()?  needsSecret,TResult? Function( String message)?  failed,}) {final _that = this;
switch (_that) {
case ServerAnswer_Found() when found != null:
return found(_that.server);case ServerAnswer_NeedsSecret() when needsSecret != null:
return needsSecret();case ServerAnswer_Failed() when failed != null:
return failed(_that.message);case _:
  return null;

}
}

}

/// @nodoc


class ServerAnswer_Found extends ServerAnswer {
  const ServerAnswer_Found({required this.server}): super._();
  

/// The server.
 final  ServerInfo server;

/// Create a copy of ServerAnswer
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ServerAnswer_FoundCopyWith<ServerAnswer_Found> get copyWith => _$ServerAnswer_FoundCopyWithImpl<ServerAnswer_Found>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ServerAnswer_Found&&(identical(other.server, server) || other.server == server));
}


@override
int get hashCode {
    return Object.hash(runtimeType,server);
}

@override
String toString() {
    return 'ServerAnswer.found(server: $server)';
}


}

/// @nodoc
abstract mixin class $ServerAnswer_FoundCopyWith<$Res> implements $ServerAnswerCopyWith<$Res> {
  factory $ServerAnswer_FoundCopyWith(ServerAnswer_Found value, $Res Function(ServerAnswer_Found) _then) = _$ServerAnswer_FoundCopyWithImpl;
@useResult
$Res call({
 ServerInfo server
});




}
/// @nodoc
class _$ServerAnswer_FoundCopyWithImpl<$Res>
    implements $ServerAnswer_FoundCopyWith<$Res> {
  _$ServerAnswer_FoundCopyWithImpl(this._self, this._then);

  final ServerAnswer_Found _self;
  final $Res Function(ServerAnswer_Found) _then;

/// Create a copy of ServerAnswer
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? server = null,}) {
  return _then(ServerAnswer_Found(
server: null == server ? _self.server : server // ignore: cast_nullable_to_non_nullable
as ServerInfo,
  ));
}


}

/// @nodoc


class ServerAnswer_NeedsSecret extends ServerAnswer {
  const ServerAnswer_NeedsSecret(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ServerAnswer_NeedsSecret);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ServerAnswer.needsSecret()';
}


}




/// @nodoc


class ServerAnswer_Failed extends ServerAnswer {
  const ServerAnswer_Failed({required this.message}): super._();
  

/// Why, in a sentence.
 final  String message;

/// Create a copy of ServerAnswer
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ServerAnswer_FailedCopyWith<ServerAnswer_Failed> get copyWith => _$ServerAnswer_FailedCopyWithImpl<ServerAnswer_Failed>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ServerAnswer_Failed&&(identical(other.message, message) || other.message == message));
}


@override
int get hashCode {
    return Object.hash(runtimeType,message);
}

@override
String toString() {
    return 'ServerAnswer.failed(message: $message)';
}


}

/// @nodoc
abstract mixin class $ServerAnswer_FailedCopyWith<$Res> implements $ServerAnswerCopyWith<$Res> {
  factory $ServerAnswer_FailedCopyWith(ServerAnswer_Failed value, $Res Function(ServerAnswer_Failed) _then) = _$ServerAnswer_FailedCopyWithImpl;
@useResult
$Res call({
 String message
});




}
/// @nodoc
class _$ServerAnswer_FailedCopyWithImpl<$Res>
    implements $ServerAnswer_FailedCopyWith<$Res> {
  _$ServerAnswer_FailedCopyWithImpl(this._self, this._then);

  final ServerAnswer_Failed _self;
  final $Res Function(ServerAnswer_Failed) _then;

/// Create a copy of ServerAnswer
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? message = null,}) {
  return _then(ServerAnswer_Failed(
message: null == message ? _self.message : message // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc
mixin _$SignInAnswer {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is SignInAnswer);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'SignInAnswer()';
}


}

/// @nodoc
class $SignInAnswerCopyWith<$Res>  {
$SignInAnswerCopyWith(SignInAnswer _, $Res Function(SignInAnswer) __);
}


/// Adds pattern-matching-related methods to [SignInAnswer].
extension SignInAnswerPatterns on SignInAnswer {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( SignInAnswer_Done value)?  done,TResult Function( SignInAnswer_NeedsCode value)?  needsCode,TResult Function( SignInAnswer_WrongPassword value)?  wrongPassword,TResult Function( SignInAnswer_Failed value)?  failed,required TResult orElse(),}){
final _that = this;
switch (_that) {
case SignInAnswer_Done() when done != null:
return done(_that);case SignInAnswer_NeedsCode() when needsCode != null:
return needsCode(_that);case SignInAnswer_WrongPassword() when wrongPassword != null:
return wrongPassword(_that);case SignInAnswer_Failed() when failed != null:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( SignInAnswer_Done value)  done,required TResult Function( SignInAnswer_NeedsCode value)  needsCode,required TResult Function( SignInAnswer_WrongPassword value)  wrongPassword,required TResult Function( SignInAnswer_Failed value)  failed,}){
final _that = this;
switch (_that) {
case SignInAnswer_Done():
return done(_that);case SignInAnswer_NeedsCode():
return needsCode(_that);case SignInAnswer_WrongPassword():
return wrongPassword(_that);case SignInAnswer_Failed():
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( SignInAnswer_Done value)?  done,TResult? Function( SignInAnswer_NeedsCode value)?  needsCode,TResult? Function( SignInAnswer_WrongPassword value)?  wrongPassword,TResult? Function( SignInAnswer_Failed value)?  failed,}){
final _that = this;
switch (_that) {
case SignInAnswer_Done() when done != null:
return done(_that);case SignInAnswer_NeedsCode() when needsCode != null:
return needsCode(_that);case SignInAnswer_WrongPassword() when wrongPassword != null:
return wrongPassword(_that);case SignInAnswer_Failed() when failed != null:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( String account)?  done,TResult Function()?  needsCode,TResult Function( String message)?  wrongPassword,TResult Function( String message)?  failed,required TResult orElse(),}) {final _that = this;
switch (_that) {
case SignInAnswer_Done() when done != null:
return done(_that.account);case SignInAnswer_NeedsCode() when needsCode != null:
return needsCode();case SignInAnswer_WrongPassword() when wrongPassword != null:
return wrongPassword(_that.message);case SignInAnswer_Failed() when failed != null:
return failed(_that.message);case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( String account)  done,required TResult Function()  needsCode,required TResult Function( String message)  wrongPassword,required TResult Function( String message)  failed,}) {final _that = this;
switch (_that) {
case SignInAnswer_Done():
return done(_that.account);case SignInAnswer_NeedsCode():
return needsCode();case SignInAnswer_WrongPassword():
return wrongPassword(_that.message);case SignInAnswer_Failed():
return failed(_that.message);}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( String account)?  done,TResult? Function()?  needsCode,TResult? Function( String message)?  wrongPassword,TResult? Function( String message)?  failed,}) {final _that = this;
switch (_that) {
case SignInAnswer_Done() when done != null:
return done(_that.account);case SignInAnswer_NeedsCode() when needsCode != null:
return needsCode();case SignInAnswer_WrongPassword() when wrongPassword != null:
return wrongPassword(_that.message);case SignInAnswer_Failed() when failed != null:
return failed(_that.message);case _:
  return null;

}
}

}

/// @nodoc


class SignInAnswer_Done extends SignInAnswer {
  const SignInAnswer_Done({required this.account}): super._();
  

/// What `open_account` takes. It holds the session: keep it in the
/// phone's keychain and nowhere else.
 final  String account;

/// Create a copy of SignInAnswer
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$SignInAnswer_DoneCopyWith<SignInAnswer_Done> get copyWith => _$SignInAnswer_DoneCopyWithImpl<SignInAnswer_Done>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is SignInAnswer_Done&&(identical(other.account, account) || other.account == account));
}


@override
int get hashCode {
    return Object.hash(runtimeType,account);
}

@override
String toString() {
    return 'SignInAnswer.done(account: $account)';
}


}

/// @nodoc
abstract mixin class $SignInAnswer_DoneCopyWith<$Res> implements $SignInAnswerCopyWith<$Res> {
  factory $SignInAnswer_DoneCopyWith(SignInAnswer_Done value, $Res Function(SignInAnswer_Done) _then) = _$SignInAnswer_DoneCopyWithImpl;
@useResult
$Res call({
 String account
});




}
/// @nodoc
class _$SignInAnswer_DoneCopyWithImpl<$Res>
    implements $SignInAnswer_DoneCopyWith<$Res> {
  _$SignInAnswer_DoneCopyWithImpl(this._self, this._then);

  final SignInAnswer_Done _self;
  final $Res Function(SignInAnswer_Done) _then;

/// Create a copy of SignInAnswer
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? account = null,}) {
  return _then(SignInAnswer_Done(
account: null == account ? _self.account : account // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class SignInAnswer_NeedsCode extends SignInAnswer {
  const SignInAnswer_NeedsCode(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is SignInAnswer_NeedsCode);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'SignInAnswer.needsCode()';
}


}




/// @nodoc


class SignInAnswer_WrongPassword extends SignInAnswer {
  const SignInAnswer_WrongPassword({required this.message}): super._();
  

/// What to say under the password.
 final  String message;

/// Create a copy of SignInAnswer
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$SignInAnswer_WrongPasswordCopyWith<SignInAnswer_WrongPassword> get copyWith => _$SignInAnswer_WrongPasswordCopyWithImpl<SignInAnswer_WrongPassword>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is SignInAnswer_WrongPassword&&(identical(other.message, message) || other.message == message));
}


@override
int get hashCode {
    return Object.hash(runtimeType,message);
}

@override
String toString() {
    return 'SignInAnswer.wrongPassword(message: $message)';
}


}

/// @nodoc
abstract mixin class $SignInAnswer_WrongPasswordCopyWith<$Res> implements $SignInAnswerCopyWith<$Res> {
  factory $SignInAnswer_WrongPasswordCopyWith(SignInAnswer_WrongPassword value, $Res Function(SignInAnswer_WrongPassword) _then) = _$SignInAnswer_WrongPasswordCopyWithImpl;
@useResult
$Res call({
 String message
});




}
/// @nodoc
class _$SignInAnswer_WrongPasswordCopyWithImpl<$Res>
    implements $SignInAnswer_WrongPasswordCopyWith<$Res> {
  _$SignInAnswer_WrongPasswordCopyWithImpl(this._self, this._then);

  final SignInAnswer_WrongPassword _self;
  final $Res Function(SignInAnswer_WrongPassword) _then;

/// Create a copy of SignInAnswer
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? message = null,}) {
  return _then(SignInAnswer_WrongPassword(
message: null == message ? _self.message : message // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class SignInAnswer_Failed extends SignInAnswer {
  const SignInAnswer_Failed({required this.message}): super._();
  

/// Why, in a sentence.
 final  String message;

/// Create a copy of SignInAnswer
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$SignInAnswer_FailedCopyWith<SignInAnswer_Failed> get copyWith => _$SignInAnswer_FailedCopyWithImpl<SignInAnswer_Failed>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is SignInAnswer_Failed&&(identical(other.message, message) || other.message == message));
}


@override
int get hashCode {
    return Object.hash(runtimeType,message);
}

@override
String toString() {
    return 'SignInAnswer.failed(message: $message)';
}


}

/// @nodoc
abstract mixin class $SignInAnswer_FailedCopyWith<$Res> implements $SignInAnswerCopyWith<$Res> {
  factory $SignInAnswer_FailedCopyWith(SignInAnswer_Failed value, $Res Function(SignInAnswer_Failed) _then) = _$SignInAnswer_FailedCopyWithImpl;
@useResult
$Res call({
 String message
});




}
/// @nodoc
class _$SignInAnswer_FailedCopyWithImpl<$Res>
    implements $SignInAnswer_FailedCopyWith<$Res> {
  _$SignInAnswer_FailedCopyWithImpl(this._self, this._then);

  final SignInAnswer_Failed _self;
  final $Res Function(SignInAnswer_Failed) _then;

/// Create a copy of SignInAnswer
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? message = null,}) {
  return _then(SignInAnswer_Failed(
message: null == message ? _self.message : message // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

// dart format on
