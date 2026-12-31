attribute highp vec4 a_position;
attribute highp vec4 a_v;
uniform highp vec4 h;
varying highp vec4 v_v;
void main() {
    gl_Position = a_position;
    v_v = a_v * min(max(h.x, 0.0), 2.0) + max(min(max(a_v.y, 0.25), 3.0), 0.5);
}
