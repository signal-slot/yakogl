varying mediump vec4 v_coords;

void myfunc (void)
{
    gl_FragColor = vec4(v_coords.xyz, 1.0);
    if (v_coords.x+v_coords.y >= 0.0)
        return;
    gl_FragColor = vec4(v_coords.wzy, 1.0);
}

void main (void)
{
    myfunc();
}
