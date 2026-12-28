#version 300 es
// textureSize: the TEXTURE_SIZE sysval, minified by the level
in highp vec4 a_pos;
in highp vec4 a_v;
out highp vec4 v_v;
void main() {
    gl_Position = a_pos;
    v_v = a_v;
}
