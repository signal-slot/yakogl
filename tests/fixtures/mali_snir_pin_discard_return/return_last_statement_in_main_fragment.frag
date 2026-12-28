varying mediump vec4 v_coords;

void main (void)
{
    gl_FragColor = vec4(v_coords.xyz, 1.0);
    return;
}
