#version 300 es
in highp vec4 a_position;
in highp vec3 a_c0;
in highp vec3 a_c1;
in highp vec3 a_c2;
out mediump mat3 v_m[2];
void main() {
    gl_Position = a_position;
    v_m[0][0] = a_c0;
    v_m[0][1] = a_c1;
    v_m[0][2] = a_c2;
    v_m[1] = mat3(a_c1, a_c2, a_c0);
}
