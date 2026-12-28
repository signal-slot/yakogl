attribute vec3 a_pos;
uniform mat4 u_view;
uniform mat4 u_proj;
varying vec3 v_dir;
void main() {
    v_dir = a_pos;
    mat4 rot = u_view;
    rot[3] = vec4(0.0, 0.0, 0.0, 1.0);
    vec4 p = u_proj * rot * vec4(a_pos, 1.0);
    gl_Position = p.xyww;
}
