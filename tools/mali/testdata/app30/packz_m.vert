attribute vec3 a_pos;
uniform mat4 u_light;
varying vec4 v_clip;
void main() {
    v_clip = u_light * vec4(a_pos, 1.0);
    gl_Position = v_clip;
}
