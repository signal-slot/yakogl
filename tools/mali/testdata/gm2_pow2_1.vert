attribute vec3 pos;
uniform mat4 world;
uniform mat4 mvp;
uniform vec3 lpos;
uniform float lrad;
uniform vec4 lcol;
varying vec3 vd;
void main()
{
    vec4 w = world * vec4(pos, 1.0);
    float fall = pow(max(1.0 - (distance(lpos, w.xyz) / lrad), 0.0), 2.0);
    vd = lcol.rgb * vec3(fall * lcol.a);
    gl_Position = mvp * vec4(pos, 1.0);
}
