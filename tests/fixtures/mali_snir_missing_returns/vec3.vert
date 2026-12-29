attribute highp vec4 a_pos;
attribute highp float a_in;
varying mediump vec4 v_c;
vec3 f(vec3 p)
{
    if (p.x > 0.0)
        return p.zyx;
}
void main()
{
    v_c = vec4(f(a_pos.xyz), 1.0);
    gl_Position = a_pos;
}
