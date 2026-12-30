attribute highp vec4 a_position;
attribute mediump vec4 a_m;
varying mediump vec2 v_a[1];
varying mediump vec2 v_b;
varying mediump vec3 v_c[2];
void main() {
    gl_Position = a_position;
    v_a[0] = a_m.xy;
    v_b = a_m.zw;
    v_c[0] = a_m.xyz;
    v_c[1] = a_m.wzy + a_m.x;
}
