attribute vec3 pos;
attribute vec3 tint;
uniform mat4 mvp;
uniform float gain;
varying vec3 vd;
void main()
{
    vd = pow(tint * gain, vec3(2.0));
    gl_Position = mvp * vec4(pos, 1.0);
}
