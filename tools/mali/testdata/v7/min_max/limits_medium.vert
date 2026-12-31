attribute highp vec4 a_position;
attribute highp vec4 a_v;
varying mediump vec4 v_v;
void main() {
    gl_Position = a_position;
    v_v = a_v;
}
