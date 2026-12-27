---
title: Đền Thiết Tượng — Demo StorML
---

# moi_stele
@entry
@hub

#if !flags.met_moi
  moi [mood: cheerful]: Ơ, ai đấy? Người của vua à? Thầy đang bận lắm, nhưng em rảnh! Lửa trong đền là lửa của em đấy nhé.
  #set flags.met_moi = true
  #set components += "fire:0"
  #emit learn_component(glyph: "fire", index: 0)
  > Bạn ghi nhớ nét {ruby("火", "hỏa")} vào sổ tay (nhấn {game.book_key} để xem). Hiện có {len(components)} phần chữ.
#else
  moi: Lại gặp ngươi rồi! Có chuyện gì cần hỏi em nữa không?
#end

* [Hỏi cách qua lò đúc ấn] -> .ask_puzzle
+ [Hỏi chuyện đời của cu Mồi] -> .life_1
+ [Hỏi chị Soi về tên cướp dưới hang] -> soi_about_bandit
* [Xuống hang ngập gặp Tên cướp] -> bandit_encounter
* [Cảm ơn em] @fallback -> END

## ask_puzzle
#if game.water_level == "low"
  moi: Nước dưới hang rút cạn rồi kìa! Xuống đó lấy khuôn ấn mang lên lò trong sảnh đi.
#else
  moi: Lò nguội ngắt thế này, đồng đủ rồi thì chỉ cần một mồi lửa của em thôi!
#end
-> moi_stele

## life_1
moi: Em là con nhà nghèo dưới làng. Năm đói, mẹ dắt em lên đền xin ăn.
moi: Thầy không nói gì, chỉ đưa em cái que cời than. Từ hôm ấy em giữ lửa.
#set flags.heard_nhuoc_sword_story = true
-> moi_stele

# soi_about_bandit
soi: Bịt mặt, mặc giáp giặc. Người lạ thì cần gì bịt mặt?
soi: Ngươi có nhìn tay hắn không? Tay cầm búa lâu năm thì chai khác tay cầm đao.

#passive skill: insight, dc: 12
  > [Thấu cảm — Thành công] Bạn chợt nhớ vết chai hổ khẩu y hệt trên tay anh Cả.
  #set clues += "bandit_is_ca"
#end
-> moi_stele

# bandit_encounter
#set flags.bandit_met = true
> Dưới lòng kênh khô cạn, một kẻ mặc áo giáp giặc đang quỳ bên nửa lưỡi kiếm gãy cắm trong bùn.

#interject
#when "ca" in active_spirits, priority: 20
  ca [mood: grim]: ... Ngươi đừng nhìn ta.
#when "soi" in active_spirits, priority: 10
  soi: Để ý kỹ mũi đao hắn kìa. Không phải kiểu đao của giặc đâu.
#end

bandit: Ấn cửa chính điện ở trong người ta đây. Muốn lấy thì bước xuống.

+ [[Thuyết phục] Nhắc tới thanh kiếm khắc tên dưới bùn] #if ("blade" in secrets) -> .persuade_blade
+ [[Mở cửa tắt] Đưa Ấn Đồng Đúc] #require("fake_seal" in inventory, reason: "Cần đúc Ấn Đồng ở lò sảnh") -> END
* [Rút bùa nghênh chiến] -> .start_fight
* [Lùi lại lên sảnh] @fallback -> moi_stele

## persuade_blade
#roll skill: persuasion, dc: 14, advantage_if: flags.heard_nhuoc_sword_story, bonus: stats.charisma_mod
#on crit_success
  bandit [mood: shaken]: Sao ngươi biết chuyện thanh kiếm thầy rèn riêng?! ... Cầm lấy ấn rồi lên chính điện mà tự nhìn cái bia!
  #set flags.bandit_spared = true
  #set inventory += "temple_seal"
  #emit achievement(id: "peaceful_seal")
  -> END
#on success
  bandit: Ngươi tinh mắt đấy. Nể lá thư ấn son trên tay ngươi, ta cho ngươi qua một lần này.
  #set approval.bandit += 2
  #set inventory += "temple_seal"
  -> END
#on failure
  bandit: Đừng nhắc tới thanh kiếm đó trước mặt ta!
  -> .start_fight
#on crit_failure
  bandit [mood: furious]: Dám khơi chuyện cũ! Đỡ nhát đao này!
  #emit combat_start(enemy: "bandit", enemy_ambush: true)
  -> END
#end

## start_fight
bandit: Rút bùa ra đi, người của vua!
#emit combat_start(enemy: "bandit", enemy_ambush: false)
-> END

# bandit_soul_shock
@bubble(priority: 10, interrupt: true, cooldown: 5)
bandit [mood: angry]: Cất ngay chữ ấy đi! Đừng gọi ai của cái lò này xuống đây!

# moi_talisman_bark
@push(channel: "subtitle")
#select shuffle
#case
  moi: Cháy lên nào!
#case
  moi: Lửa của em chưa tắt đêm nào đâu nhé!
#case
  moi: Giữ cho ấm tay!
#end
