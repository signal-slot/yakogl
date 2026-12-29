varying mediump vec4 v_coords;

void myfunc (void)
{
    gl_FragColor = vec4(v_coords.xyz, 1.0);
    if (false)
        return;
    gl_FragColor = vec4(v_coords.wzy, 1.0);
}

void main (void)
{
    myfunc();
}
