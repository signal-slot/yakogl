attribute highp vec4 a_position;
attribute highp vec4 a_h;
varying highp float v_a[1];
varying highp vec3 v_b;
void main() {
    gl_Position = a_position;
    v_a[0] = a_h.w;
    v_b = a_h.xyz;
}
