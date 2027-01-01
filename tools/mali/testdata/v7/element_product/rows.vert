// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
// A vector times a structure's matrix, at one place and at an index.
struct Bone {
    highp mat4 inverse;
    mediump mat3 normal;
};
uniform Bone u_root;
uniform Bone u_bone[2];
uniform highp mat4 u_mvp;
uniform int u_at;
attribute highp vec4 a_position;
attribute mediump vec3 a_normal;
varying mediump vec3 v_normal;
void main() {
    gl_Position = u_mvp * (a_position * u_root.inverse);
    v_normal = a_normal * u_root.normal + a_normal * u_bone[u_at].normal;
}
