attribute vec4 a_pos;
attribute vec3 a_dir;
varying highp vec3 v_dir;
void main() {
    v_dir = a_dir;
    gl_Position = a_pos;
}
