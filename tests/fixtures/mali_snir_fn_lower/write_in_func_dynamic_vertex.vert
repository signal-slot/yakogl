attribute highp vec4 a_coords;
attribute highp vec4 a_position;
varying mediump vec4 v_color;

void myfunc (void)
{
    v_color = vec4(a_coords.xyz, 1.0);
    if (a_coords.x+a_coords.y >= 0.0)
        return;
    v_color = vec4(a_coords.wzy, 1.0);
}

void main (void)
{
    gl_Position = a_position;
    myfunc();
}
