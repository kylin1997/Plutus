#import <CloudKit/CloudKit.h>
#import <Foundation/Foundation.h>
#include <string.h>

typedef void (^Reply)(NSDictionary *);

static NSDictionary *failure(NSError *error) {
    return @{@"error":error.localizedDescription ?: @"iCloud 暂不可用"};
}

static CKRecordZoneID *ledgerZone(void) {
    return [[CKRecordZoneID alloc] initWithZoneName:@"PlutusLedger" ownerName:CKCurrentUserDefaultName];
}

static void pull(CKDatabase *db, NSString *cursor, Reply reply) {
    CKRecordZoneID *zone = ledgerZone();
    CKFetchRecordZoneChangesConfiguration *config = [CKFetchRecordZoneChangesConfiguration new];
    if (cursor.length > 0) {
        NSData *data = [[NSData alloc] initWithBase64EncodedString:cursor options:0];
        if (data) {
            config.previousServerChangeToken =
                [NSKeyedUnarchiver unarchivedObjectOfClass:CKServerChangeToken.class fromData:data error:nil];
        }
    }
    CKFetchRecordZoneChangesOperation *fetch = [[CKFetchRecordZoneChangesOperation alloc]
        initWithRecordZoneIDs:@[zone] configurationsByRecordZoneID:@{zone:config}];
    fetch.fetchAllChanges = YES;
    NSMutableArray *events = [NSMutableArray array];
    __block CKServerChangeToken *next = nil;
    __block NSError *zoneError = nil;
    __block BOOL malformed = NO;
    fetch.recordChangedBlock = ^(CKRecord *record) {
        if (![record.recordType isEqual:@"PlutusChange"]) return;
        NSString *payload = record[@"event"];
        NSData *bytes = [payload dataUsingEncoding:NSUTF8StringEncoding];
        NSMutableDictionary *event = bytes ?
            [NSJSONSerialization JSONObjectWithData:bytes options:NSJSONReadingMutableContainers error:nil] : nil;
        if (![event isKindOfClass:NSDictionary.class]) {
            malformed = YES;
            return;
        }
        if (record.modificationDate) {
            event[@"confirmed_at"] = [[NSISO8601DateFormatter new] stringFromDate:record.modificationDate];
        }
        [events addObject:event];
    };
    fetch.recordZoneFetchCompletionBlock = ^(CKRecordZoneID *zoneID, CKServerChangeToken *token,
        NSData *clientToken, BOOL more, NSError *error) {
        next = token;
        if (error) zoneError = error;
    };
    fetch.fetchRecordZoneChangesCompletionBlock = ^(NSError *error) {
        NSError *problem = zoneError ?: error;
        if (problem.code == CKErrorChangeTokenExpired && cursor.length > 0) {
            pull(db, @"", reply);
        } else if (problem) {
            reply(failure(problem));
        } else if (malformed || !next) {
            reply(@{@"error":@"iCloud 变更记录或游标缺失"});
        } else {
            NSError *archiveError = nil;
            NSData *encoded = [NSKeyedArchiver archivedDataWithRootObject:next
                requiringSecureCoding:YES error:&archiveError];
            if (!encoded) reply(failure(archiveError));
            else reply(@{@"events":events, @"cursor":[encoded base64EncodedStringWithOptions:0]});
        }
    };
    [db addOperation:fetch];
}

static void fetchHeads(CKDatabase *db, NSArray *members, NSUInteger index,
    NSMutableArray *heads, void (^done)(NSDictionary *)) {
    if (index == members.count) {
        done(nil);
        return;
    }
    NSDictionary *event = members[index];
    CKRecordID *headID = [[CKRecordID alloc] initWithRecordName:event[@"key"] zoneID:ledgerZone()];
    [db fetchRecordWithID:headID completionHandler:^(CKRecord *current, NSError *error) {
        if (error && error.code != CKErrorUnknownItem) {
            done(failure(error));
            return;
        }
        if ([current[@"version"] longLongValue] + 1 != [event[@"version"] longLongValue]) {
            done(@{@"changed":@YES});
            return;
        }
        CKRecord *head = current ?: [[CKRecord alloc] initWithRecordType:@"PlutusHead" recordID:headID];
        head[@"version"] = event[@"version"];
        [heads addObject:head];
        fetchHeads(db, members, index + 1, heads, done);
    }];
}

static void push(CKDatabase *db, NSDictionary *event, Reply reply) {
    CKRecordID *changeID = [[CKRecordID alloc] initWithRecordName:
        [@"e:" stringByAppendingString:event[@"operation"]] zoneID:ledgerZone()];
    [db fetchRecordWithID:changeID completionHandler:^(CKRecord *existing, NSError *error) {
        if (existing) {
            NSData *bytes = [existing[@"event"] dataUsingEncoding:NSUTF8StringEncoding];
            NSDictionary *stored = bytes ? [NSJSONSerialization JSONObjectWithData:bytes options:0 error:nil] : nil;
            if (![stored isEqual:event] || !existing.modificationDate) {
                reply(@{@"error":@"同一操作的本机与云端内容不同"});
            } else {
                reply(@{@"confirmed_at":[[NSISO8601DateFormatter new] stringFromDate:existing.modificationDate]});
            }
            return;
        }
        if (error && error.code != CKErrorUnknownItem) {
            reply(failure(error));
            return;
        }
        NSArray *members = event[@"members"] ?: @[event];
        NSMutableArray *records = [NSMutableArray array];
        fetchHeads(db, members, 0, records, ^(NSDictionary *problem) {
            if (problem) {
                reply(problem);
                return;
            }
            CKRecord *change = [[CKRecord alloc] initWithRecordType:@"PlutusChange" recordID:changeID];
            NSData *bytes = [NSJSONSerialization dataWithJSONObject:event options:0 error:nil];
            if (!bytes) {
                reply(@{@"error":@"无法编码同步记录"});
                return;
            }
            change[@"event"] = [[NSString alloc] initWithData:bytes encoding:NSUTF8StringEncoding];
            [records addObject:change];
            CKModifyRecordsOperation *save = [[CKModifyRecordsOperation alloc]
                initWithRecordsToSave:records recordIDsToDelete:nil];
            save.savePolicy = CKRecordSaveIfServerRecordUnchanged;
            save.atomic = YES;
            save.modifyRecordsCompletionBlock = ^(NSArray<CKRecord *> *saved,
                NSArray<CKRecordID *> *deleted, NSError *problem) {
                NSDictionary *partial = problem.userInfo[CKPartialErrorsByItemIDKey];
                BOOL changed = problem.code == CKErrorServerRecordChanged;
                for (NSError *item in partial.allValues) {
                    changed |= item.code == CKErrorServerRecordChanged;
                }
                if (changed) {
                    reply(@{@"changed":@YES});
                } else if (problem) {
                    reply(failure(problem));
                } else {
                    for (CKRecord *record in saved) {
                        if ([record.recordID isEqual:changeID] && record.modificationDate) {
                            reply(@{@"confirmed_at":[[NSISO8601DateFormatter new] stringFromDate:record.modificationDate]});
                            return;
                        }
                    }
                    reply(@{@"error":@"缺少云端确认时间"});
                }
            };
            [db addOperation:save];
        });
    }];
}

static void requestCloud(NSDictionary *input, Reply reply) {
    CKContainer *container = [CKContainer containerWithIdentifier:@"iCloud.com.plutus.ledger"];
    [container fetchUserRecordIDWithCompletionHandler:^(CKRecordID *owner, NSError *error) {
        if (error || !owner) {
            reply(failure(error));
            return;
        }
        if ([input[@"action"] isEqual:@"identity"]) {
            reply(@{@"owner":owner.recordName});
            return;
        }
        if (![owner.recordName isEqual:input[@"owner"]]) {
            reply(@{@"error":@"iCloud 账户已切换，已暂停同步"});
            return;
        }
        CKDatabase *db = container.privateCloudDatabase;
        if ([input[@"action"] isEqual:@"push"]) {
            push(db, input[@"event"], reply);
        } else if ([input[@"cursor"] length] > 0) {
            pull(db, input[@"cursor"], reply);
        } else {
            CKRecordZone *zone = [[CKRecordZone alloc] initWithZoneID:ledgerZone()];
            [db saveRecordZone:zone completionHandler:^(CKRecordZone *saved, NSError *problem) {
                if (problem) reply(failure(problem));
                else pull(db, @"", reply);
            }];
        }
    }];
}

char *plutus_cloud_request(const char *json) {
    @autoreleasepool {
        NSData *bytes = [NSData dataWithBytes:json length:strlen(json)];
        NSDictionary *input = [NSJSONSerialization JSONObjectWithData:bytes options:0 error:nil];
        dispatch_semaphore_t ready = dispatch_semaphore_create(0);
        __block NSDictionary *response;
        @try {
            requestCloud(input, ^(NSDictionary *result) {
                response = result;
                dispatch_semaphore_signal(ready);
            });
            if (dispatch_semaphore_wait(ready, dispatch_time(DISPATCH_TIME_NOW, 45 * NSEC_PER_SEC))) {
                return NULL;
            }
            NSData *out = [NSJSONSerialization dataWithJSONObject:response options:0 error:nil];
            if (!out) return NULL;
            return strdup([[[NSString alloc] initWithData:out encoding:NSUTF8StringEncoding] UTF8String]);
        } @catch (NSException *exception) {
            return NULL;
        }
    }
}
