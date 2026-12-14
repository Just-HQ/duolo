/// Pairing takes precedence without consuming the one-time guide.
public enum AccessFlow: Equatable {
    case pairing, guide, none

    public static func next(pairing: Bool, seen: Bool) -> Self {
        if pairing { return .pairing }
        return seen ? .none : .guide
    }
}

public enum PermissionAction: Equatable {
    case request, settings, granted

    public static func resolve(granted: Bool, canRequest: Bool) -> Self {
        if granted { return .granted }
        return canRequest ? .request : .settings
    }
}
