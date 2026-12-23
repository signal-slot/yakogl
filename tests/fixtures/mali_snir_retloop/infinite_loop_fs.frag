varying mediump vec4 v_coords;
uniform int ui_zero;

mediump vec4 getCoords (void)
{
    for (int i = 1; i < 10; i += ui_zero)
        return v_coords;
    return v_coords.wzyx;
}

void main (void)
{
    gl_FragColor = vec4(getCoords().xyz, 1.0);
    return;
}
